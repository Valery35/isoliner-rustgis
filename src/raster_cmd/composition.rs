//! 4.03. Build section-coordinate and world-coordinate bed polygons from project layers.
use crate::{geotiff, qgis_bridge, section::Surface};
use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

pub(crate) fn uses_layers(p: &J) -> bool {
    p["q_line"].is_string()
        && p["parameters"].as_str().unwrap_or("").trim().is_empty()
        && !p["parameters"].is_object()
}

fn raster(host: &mut dyn Call, dir: &Path, p: &J, key: &str) -> Result<(u16, Surface), String> {
    let layer = p[key]["layer"]
        .as_str()
        .ok_or_else(|| format!("Select {key}"))?;
    let band = p[format!("{key}_BAND")].as_f64().unwrap_or(1.);
    if !(1.0..=u32::MAX as f64).contains(&band) || band.fract() != 0. {
        return Err(format!("{key}: invalid band number"));
    }
    let path = dir.join(format!("{key}.tif"));
    host.call(
        "share.exportRaster",
        json!({"layer":layer, "band":band as u32, "path":path}),
    )?;
    let grid = geotiff::read(&path)?;
    if !grid.is_north_up() {
        return Err(format!("{key}: select a north-up raster"));
    }
    let epsg = grid
        .epsg()
        .ok_or_else(|| format!("{key}: raster has no EPSG code"))?;
    Ok((epsg, super::profiles::read_surface(grid)))
}

// QGIS uses np.round (ties to even) for nearest. Bilinear requires all four
// cells, including zero-weight neighbours, to be in bounds and finite.
fn sample(s: &Surface, (x, y): (f64, f64), linear: bool) -> f64 {
    let x = (x - s.gt[0]) / s.gt[1] - 0.5;
    let y = (y - s.gt[3]) / s.gt[5] - 0.5;
    let cell = |i: i64, j: i64| {
        if i >= 0 && j >= 0 && (i as usize) < s.cols && (j as usize) < s.rows {
            s.data[j as usize * s.cols + i as usize]
        } else {
            f64::NAN
        }
    };
    if !linear {
        return cell(x.round_ties_even() as i64, y.round_ties_even() as i64);
    }
    let (a, b) = (x.floor(), y.floor());
    let (i, j) = (a as i64, b as i64);
    let (dx, dy) = (x - a, y - b);
    cell(i, j) * (1. - dx) * (1. - dy)
        + cell(i + 1, j) * dx * (1. - dy)
        + cell(i, j + 1) * (1. - dx) * dy
        + cell(i + 1, j + 1) * dx * dy
}

struct Station {
    d: f64,
    xy: (f64, f64),
    top: f64,
    bottom: f64,
    comp: f64,
}
impl Station {
    fn valid(&self) -> bool {
        self.top.is_finite() && self.bottom.is_finite() && self.comp.is_finite()
    }
}

fn stations(
    parts: &[Vec<(f64, f64)>],
    grids: &[Surface; 3],
    step: f64,
    linear: bool,
) -> Result<Vec<Station>, String> {
    let mut length = 0.;
    let mut edges = Vec::new();
    for part in parts {
        for w in part.windows(2) {
            let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let len = dx.hypot(dy);
            if len > 0. {
                edges.push((length, len, w[0], dx, dy));
                length += len;
            }
        }
    }
    let nseg = (length / step).ceil().max(2.);
    if length <= 0. || !length.is_finite() || !(step > 0. && step.is_finite()) || nseg > 100_000. {
        return Err("Invalid section length or spacing (maximum 100,000 intervals)".into());
    }
    let mut edge = 0;
    let nseg = nseg as usize;
    let mut out = Vec::with_capacity(nseg + 1);
    for i in 0..=nseg {
        let d = if i == nseg {
            length
        } else {
            i as f64 * (length / nseg as f64)
        };
        while edge + 1 < edges.len() && d > edges[edge].0 + edges[edge].1 {
            edge += 1;
        }
        let (start, len, from, dx, dy) = edges[edge];
        let t = ((d - start) / len).clamp(0., 1.);
        let xy = (from.0 + dx * t, from.1 + dy * t);
        out.push(Station {
            d,
            xy,
            top: sample(&grids[0], xy, true),
            bottom: sample(&grids[1], xy, true),
            comp: sample(&grids[2], xy, linear),
        });
    }
    Ok(out)
}

fn polygons(
    s: &[Station],
    categorical: bool,
    vex: f64,
    want_2d: bool,
    want_3d: bool,
) -> (Vec<J>, Vec<J>) {
    let (mut draw, mut world) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i + 1 < s.len() {
        if !s[i].valid() {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let (value, class);
        if categorical {
            let c = s[i].comp.round_ties_even();
            while j < s.len() && s[j].valid() && s[j].comp.round_ties_even() == c {
                j += 1;
            }
            j -= 1;
            if j == i {
                i += 1;
                continue;
            }
            (value, class) = (J::Null, json!(c as i64));
        } else {
            if !s[j].valid() {
                i += 1;
                continue;
            }
            (value, class) = (json!((s[i].comp + s[j].comp) * 0.5), J::Null);
        }
        let props = json!({"value":value,"class":class,"d0":s[i].d,"d1":s[j].d});
        for (requested, output, is_world) in
            [(want_2d, &mut draw, false), (want_3d, &mut world, true)]
        {
            if !requested {
                continue;
            }
            let mut ring = Vec::with_capacity(2 * (j - i + 1) + 1);
            let point = |s: &Station, z: f64| {
                if is_world {
                    json!([s.xy.0, s.xy.1, z])
                } else {
                    json!([s.d, z * vex])
                }
            };
            for p in &s[i..=j] {
                ring.push(point(p, p.top));
            }
            for p in s[i..=j].iter().rev() {
                ring.push(point(p, p.bottom));
            }
            ring.push(point(&s[i], s[i].top));
            output.push(json!({"type":"Feature","properties":props,"geometry":{"type":"Polygon","coordinates":[ring]}}));
        }
        i = if categorical { j + 1 } else { j };
    }
    (draw, world)
}

const SECTION_CRS: &str = r#"ENGCRS["Isoliner section drawing",EDATUM["Section drawing datum"],CS[Cartesian,2],AXIS["distance (D)",unspecified,ORDER[1],LENGTHUNIT["metre",1]],AXIS["elevation (H)",unspecified,ORDER[2],LENGTHUNIT["metre",1]]]"#;

fn source_names(fc: &J) -> Vec<String> {
    let names = fc["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["properties"].as_object())
        .flat_map(|p| p.keys().cloned())
        .collect::<std::collections::BTreeSet<_>>();
    names.into_iter().collect()
}

fn polygon_style(params: &J) -> Result<Option<String>, String> {
    let Some(name) = params["polygon_qml"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(None);
    };
    let path = Path::new(name);
    if !path.is_absolute()
        || !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("qml"))
    {
        return Err("Select an absolute path to a QGIS polygon style (.qml)".into());
    }
    let text = fs::read_to_string(path).map_err(|e| format!("{name}: {e}"))?;
    // A QGIS-exported QML may include a DOCTYPE. Never resolve external entities.
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(&text, options)
        .map_err(|e| format!("{name}: {e}"))?;
    if !doc.root_element().has_tag_name("qgis") {
        return Err(format!("{name}: expected a QGIS style"));
    }
    Ok(Some(text))
}

fn write_layer(path: &Path, fc: &J, style: Option<&str>) -> Result<(), String> {
    let file = fs::File::create(path).map_err(|e| e.to_string())?;
    let mut stream = BufWriter::new(file);
    serde_json::to_writer(&mut stream, fc).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;
    if let Some(text) = style {
        let sidecar = path.with_extension("qml");
        fs::write(&sidecar, text).map_err(|e| format!("{}: {e}", sidecar.display()))?;
    }
    Ok(())
}
/// Keep the final layers where reopening a saved project still finds them.
/// Only the intermediate raster bands use the system temporary directory.
fn results_dir(run: &Path) -> Result<std::path::PathBuf, String> {
    use std::{env, path::PathBuf};
    let root = env::var_os("RUSTGIS_APP_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| {
            env::var_os("HOME").map(|home| {
                let home = PathBuf::from(home);
                if cfg!(target_os = "macos") {
                    home.join("Library/Application Support")
                } else {
                    home.join(".local/share")
                }
            })
        })
        .ok_or("Cannot find the user data directory")?;
    let dir = root
        .join("IsolinerRustGIS")
        .join("results")
        .join(run.file_name().ok_or("Missing run identifier")?);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}
pub(crate) fn run(host: &mut dyn Call, params: &J, lang: Lang) -> Result<J, String> {
    let style = polygon_style(params)?;
    let p = qgis_bridge::form_parameters("composition-on-section", params)?;
    let dir = super::run_dir("composition-on-section")?;
    let (epsg, top) = raster(host, &dir, &p, "TOP")?;
    let (be, bottom) = raster(host, &dir, &p, "BOTTOM")?;
    let (ce, comp) = raster(host, &dir, &p, "COMP")?;
    if epsg != be || epsg != ce {
        return Err("Use rasters in the same CRS for a section".into());
    }
    let layer = p["LINE"]["layer"].as_str().ok_or("Select a section line")?;
    let lines = host.call(
        "host.features",
        json!({"layer":layer,"crs":format!("EPSG:{epsg}")}),
    )?;
    let mut skip = source_names(&lines);
    let parts = lines["features"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| super::line_parts(&f["geometry"]))
        .find(|parts| parts.iter().any(|line| line.len() > 1))
        .ok_or("No section line")?;
    let grids = [top, bottom, comp];
    let categorical = p["MODE"] == 1;
    let step = p["STEP"].as_f64().unwrap_or(0.);
    let step = if step == 0. {
        grids.iter().map(|s| s.gt[1]).fold(f64::INFINITY, f64::min)
    } else {
        step
    };
    let stations = stations(&parts, &grids, step, !categorical && p["SAMPLING"] != 1)?;
    let scale = p["VEXAG"].as_f64().unwrap_or(10.);
    let (low, high) = stations
        .iter()
        .flat_map(|s| [s.top, s.bottom])
        .filter(|v| v.is_finite())
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
            (l.min(v), h.max(v))
        });
    let mut vex = if matches!(p["VMODE"].as_u64(), None | Some(0)) {
        if high > low && scale > 0. {
            stations.last().ok_or("Empty line")?.d / (scale * (high - low))
        } else {
            1.
        }
    } else {
        scale
    };
    if let Some(def) = p["DEF"]["layer"].as_str() {
        let fc = host.call("host.features", json!({"layer":def}))?;
        skip.extend(source_names(&fc));
        let v = fc["features"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|f| !super::line_parts(&f["geometry"]).is_empty())
            .map(|f| &f["properties"]["vex"]);
        vex = v
            .and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|v| v.parse().ok()))
            })
            .filter(|v| v.is_finite() && *v != 0.)
            .unwrap_or(1.);
    }
    let want_2d = p["OUTPUT_2D"].as_bool().unwrap_or(true);
    let want_3d = p["OUTPUT_3D"].as_bool().unwrap_or(false);
    if !want_2d && !want_3d {
        return Err("Select a drawing or 3D output".into());
    }
    let (draw, world) = polygons(&stations, categorical, vex, want_2d, want_3d);
    let count = draw.len().max(world.len());
    if count == 0 {
        return Err("No valid intervals where the line intersects the bed and composition".into());
    }
    let plan = crate::field_format::plan_for(
        &["value", "d0", "d1"],
        &[
            ("value", "Среднее значение"),
            ("d0", "Начало среза по разрезу, м"),
            ("d1", "Конец среза по разрезу, м"),
        ],
        &[],
        &skip,
    );
    let add = params["add_outputs"].as_bool().unwrap_or(true);
    let result_dir = results_dir(&dir)?;
    let mut outputs = Vec::new();
    let mut display = Vec::new();
    for (key, title, mut features, crs) in [
        (
            "OUTPUT_2D",
            super::t(lang, "Состав пласта (чертёж)", "Bed composition (drawing)"),
            draw,
            SECTION_CRS.to_owned(),
        ),
        (
            "OUTPUT_3D",
            super::t(lang, "Состав пласта (3D)", "Bed composition (3D)"),
            world,
            format!("EPSG:{epsg}"),
        ),
    ] {
        if features.is_empty() {
            continue;
        }
        for feature in &mut features {
            for (name, &spec) in &plan {
                if let Some(v) = feature["properties"][name].as_f64() {
                    feature["properties"][name] = json!(crate::field_format::round_value(v, spec));
                }
            }
        }
        let path = result_dir.join(format!("{key}.geojson"));
        let mut fc = json!({"type":"FeatureCollection","crs":{"type":"name","properties":{"name":crs}},"features":features});
        write_layer(&path, &fc, style.as_deref())?;
        let mut display_path = path.clone();
        if key == "OUTPUT_2D" && add {
            // Only the rendering copy uses the same metric canvas as 4.01.
            fc["crs"]["properties"]["name"] = json!("EPSG:3857");
            display_path = result_dir.join("drawing-preview.geojson");
            write_layer(&display_path, &fc, style.as_deref())?;
        }
        display.push((title, display_path));
        outputs.push(json!({"key":key,"label":title,"path":path}));
    }
    let mut messages = vec![format!(
        "{}: {count}",
        super::t(lang, "Построено полигонов", "Polygons built")
    )];
    let files: Vec<_> = outputs
        .iter()
        .filter_map(|item| item["path"].as_str())
        .collect();
    for item in &outputs {
        messages.push(format!(
            "{} — {}",
            item["label"].as_str().unwrap_or_default(),
            item["path"].as_str().unwrap_or_default()
        ));
    }
    if add {
        for (name, path) in display {
            if let Err(reason) = host.call("layer.addData", json!({"name":name,"path":path})) {
                messages.push(format!("{name}: {reason}"));
            }
        }
    }
    Ok(json!({"report":messages.join("\n"),"outputs":outputs,"messages":messages,"files":files}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_polygon_style_travels_with_the_geojson() -> Result<(), String> {
        let dir = super::super::run_dir("composition-style-test")?;
        let template = dir.join("source.qml");
        let qml = "<!DOCTYPE qgis><qgis version='3.40'><renderer-v2/></qgis>";
        fs::write(&template, qml).map_err(|e| e.to_string())?;
        let style = polygon_style(&json!({"polygon_qml":template}))?;
        let data = json!({"type":"FeatureCollection","features":[]});
        let output = dir.join("drawing.geojson");
        write_layer(&output, &data, style.as_deref())?;
        assert_eq!(
            fs::read_to_string(output.with_extension("qml")).map_err(|e| e.to_string())?,
            qml
        );

        let plain = dir.join("plain.geojson");
        write_layer(&plain, &data, polygon_style(&json!({}))?.as_deref())?;
        assert!(!plain.with_extension("qml").exists());
        fs::write(&template, "<other/>").map_err(|e| e.to_string())?;
        assert!(polygon_style(&json!({"polygon_qml":template})).is_err());
        fs::remove_dir_all(dir).map_err(|e| e.to_string())
    }

    #[test]
    fn qgis_rounding_and_sampling_footprint() {
        let surface = Surface {
            data: vec![0., 10., 20., 30., 40., 50.],
            rows: 2,
            cols: 3,
            gt: [0., 1., 0., 2., 0., -1.],
        };
        assert_eq!(sample(&surface, (1., 1.), false), 0.);
        assert_eq!(sample(&surface, (2., 1.), false), 20.);
        assert_eq!(sample(&surface, (1., 1.), true), 20.);
        assert!(sample(&surface, (2.5, 1.5), true).is_nan());
    }
    #[test]
    fn gaps_and_categorical_runs_follow_reference() {
        let stations = [0., 0., f64::NAN, 1., 2., 2., 2.]
            .iter()
            .enumerate()
            .map(|(i, &comp)| Station {
                d: i as f64,
                xy: (i as f64, 100.),
                top: 10.,
                bottom: 5.,
                comp,
            })
            .collect::<Vec<_>>();
        let (draw, world) = polygons(&stations, true, 2., true, true);
        assert_eq!(draw.len(), 2);
        assert_eq!(
            draw[1]["properties"],
            json!({"class":2,"value":null,"d0":4.,"d1":6.})
        );
        assert_eq!(draw[1]["geometry"]["coordinates"][0][0], json!([4., 20.]));
        assert_eq!(
            world[1]["geometry"]["coordinates"][0][0],
            json!([4., 100., 10.])
        );
        let (continuous, _) = polygons(&stations, false, 1., true, false);
        assert_eq!(continuous.len(), 4);
        assert_eq!(continuous[1]["properties"]["value"], 1.5);
    }
}
