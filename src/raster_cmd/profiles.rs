use super::{NODATA, add_raster, export_raster_as, line_parts, run_dir, t};
use crate::{
    demo_section,
    geotiff::{self, Grid},
    section::{self, Surface},
};
use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};
use std::{fmt::Write as _, fs, path::Path};

type Point = (f64, f64);
type Profile = (Vec<f64>, Vec<Vec<f64>>);

fn sample(line: &[Point], surfaces: &[Surface], step: f64) -> Result<Profile, String> {
    let length = section::polyline_length(line);
    if !length.is_finite() || length <= 0. || length / step > 100_000. {
        return Err(
            "Section length or sampling interval is invalid. Use at most 100,000 stations.".into(),
        );
    }
    Ok(section::sample_section(line, surfaces, step))
}

fn draw(
    dir: &Path,
    index: usize,
    names: &[String],
    (stations, values): &Profile,
    vex: f64,
    lang: Lang,
) -> Result<Vec<String>, String> {
    let mut elevations = values.iter().flatten().copied().filter(|z| z.is_finite());
    let first = elevations
        .next()
        .ok_or("No surface data along the section")?;
    let (low, high) = elevations.fold((first, first), |(lo, hi), z| (lo.min(z), hi.max(z)));
    let span = (high - low).max(1.);
    let length = stations.last().copied().unwrap_or(1.);
    let scale = (760. / length).min(370. / (span * vex));
    let left = 92.;
    let bottom = 445.;
    let plot_width = scale * length;
    let plot_height = scale * span * vex;
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 900 540" font-family="sans-serif"><rect width="900" height="540" fill="white"/>"##,
    );
    let title = t(lang, "Разрез", "Section");
    let _ = write!(
        svg,
        r##"<text x="92" y="35" font-size="19">{title} {index}</text><path d="M {left} {} V {bottom} H {}" fill="none" stroke="#334155"/>"##,
        bottom - plot_height,
        left + plot_width
    );
    for i in 0..=5 {
        let ratio = f64::from(i) / 5.;
        let (x, y) = (left + ratio * plot_width, bottom - ratio * plot_height);
        let _ = write!(
            svg,
            r##"<path d="M {x} {bottom} v 5 M {left} {y} h -5" stroke="#334155"/><text x="{x}" y="468" text-anchor="middle" font-size="11">{:.1}</text><text x="82" y="{y}" text-anchor="end" font-size="11">{:.1}</text>"##,
            ratio * length,
            low + ratio * span
        );
    }
    let x_label = t(lang, "Расстояние, м", "Distance, m");
    let y_label = t(lang, "Отметка, м", "Elevation, m");
    let _ = write!(
        svg,
        r##"<text x="450" y="494" text-anchor="middle" font-size="13">{x_label}</text><text x="24" y="260" transform="rotate(-90 24 260)" text-anchor="middle" font-size="13">{y_label}</text><text x="92" y="518" font-size="12">V × {vex}</text>"##
    );
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record(std::iter::once("distance_m").chain(names.iter().map(String::as_str)))
        .map_err(|e| e.to_string())?;
    for (i, d) in stations.iter().enumerate() {
        let row = std::iter::once(d.to_string()).chain(values.iter().map(|v| {
            if v[i].is_finite() {
                v[i].to_string()
            } else {
                String::new()
            }
        }));
        csv.write_record(row).map_err(|e| e.to_string())?;
    }
    let colors = [
        "#0369a1", "#9f1239", "#15803d", "#7e22ce", "#b45309", "#0f766e",
    ];
    for (i, zs) in values.iter().enumerate() {
        let mut path = String::new();
        let mut previous = false;
        for (&d, &z) in stations.iter().zip(zs) {
            if !z.is_finite() {
                previous = false;
                continue;
            }
            let x = left + d * scale;
            let y = bottom - (z - low) * scale * vex;
            let _ = write!(path, "{} {x:.3} {y:.3} ", if previous { 'L' } else { 'M' });
            previous = true;
        }
        let color = colors[i % colors.len()];
        let name = names[i]
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let _ = write!(
            svg,
            r##"<path d="{path}" fill="none" stroke="{color}" stroke-width="2"><title>{name}</title></path>"##
        );
        let legend_x = 95 + i % 3 * 265;
        let legend_y = 55 + i / 3 * 15;
        let short = name.chars().take(44).collect::<String>();
        // Truncate before escaping so a long name cannot split an entity.
        let short = if name.chars().count() > 44 {
            names[i]
                .chars()
                .take(37)
                .collect::<String>()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                + "…"
        } else {
            short
        };
        let _ = write!(
            svg,
            r##"<text x="{legend_x}" y="{legend_y}" fill="{color}" font-size="11">{short}</text>"##
        );
    }
    svg.push_str("</svg>");
    let drawing = dir.join(format!("section-{index}.svg"));
    let table = dir.join(format!("section-{index}.csv"));
    fs::write(&drawing, svg).map_err(|e| e.to_string())?;
    fs::write(&table, csv.into_inner().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(vec![
        drawing.display().to_string(),
        table.display().to_string(),
    ])
}

pub(super) fn read_surface(grid: Grid) -> Surface {
    let (x, y) = grid.origin();
    let data = grid
        .z
        .into_iter()
        .zip(grid.mask)
        .map(|(z, skip)| if skip { f64::NAN } else { z })
        .collect();
    Surface {
        data,
        rows: grid.height,
        cols: grid.width,
        gt: [x, grid.cell.0, 0., y, 0., -grid.cell.1],
    }
}

pub(crate) fn profile(host: &mut dyn Call, params: &J, lang: Lang) -> Result<J, String> {
    let layer = params["line"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Select a section line")?;
    let names = (1..=6)
        .filter_map(|i| params[format!("surface_{i}")].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if names.is_empty() {
        return Err("Select at least one surface".into());
    }
    let dir = run_dir("section-along-line")?;
    let mut surfaces = Vec::new();
    let mut epsg = None;
    for (i, name) in names.iter().enumerate() {
        let grid = export_raster_as(host, name, &dir, &format!("surface-{i}"))?;
        let code = grid
            .epsg()
            .filter(|&v| (32601..=32660).contains(&v) || (32701..=32760).contains(&v))
            .ok_or("The native section requires WGS 84 UTM surfaces")?;
        if epsg.replace(code).is_some_and(|prev| prev != code) {
            return Err("All surfaces must share one UTM CRS".into());
        }
        if !grid.is_north_up() {
            return Err("Use a north-up surface raster".into());
        }
        surfaces.push(read_surface(grid));
    }
    let step = params["step"].as_f64().unwrap_or(0.);
    let vex = params["vertical_scale"].as_f64().unwrap_or(1.);
    if step < 0. || !(0.01..=1000.).contains(&vex) {
        return Err("Use a nonnegative step and vertical exaggeration 0.01–1000".into());
    }
    let step = if step == 0. {
        surfaces
            .iter()
            .map(|s| s.gt[1].min(-s.gt[5]))
            .fold(f64::INFINITY, f64::min)
    } else {
        step
    };
    if !step.is_finite() || step <= 0. {
        return Err("Invalid raster cell size".into());
    }
    let fc = host.call(
        "host.features",
        json!({"layer":layer,"crs":format!("EPSG:{}",epsg.unwrap_or_default())}),
    )?;
    let lines = fc["features"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|f| line_parts(&f["geometry"]))
        .filter(|part| part.len() >= 2)
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return Err("The layer has no section lines".into());
    }
    if lines.len() > 100 {
        return Err("Select at most 100 section lines per run".into());
    }
    let mut paths = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let profile = sample(line, &surfaces, step)?;
        paths.extend(draw(&dir, i + 1, &names, &profile, vex, lang)?);
    }
    Ok(json!({"report":paths.join("\n"),"messages":paths,"files":paths}))
}

pub(crate) fn demo(host: &mut dyn Call, p: &J, lang: Lang) -> Result<J, String> {
    let v = |k: &str, d: f64| p[k].as_f64().unwrap_or(d);
    let (cell, x, y) = (v("cell", 10.), v("x", 500000.), v("y", 6500000.));
    let epsg = p["epsg"].as_u64().unwrap_or(32640);
    if !(0.1..=1000.).contains(&cell)
        || !((32601..=32660).contains(&epsg) || (32701..=32760).contains(&epsg))
    {
        return Err("Use a cell size from 0.1 to 1000 m and a WGS 84 UTM EPSG code".into());
    }
    let dir = run_dir("section-demo")?;
    let mut grid = Grid::from_geotransform(100, 100, x, y, cell);
    grid.set_utm(epsg as u16);
    let surfaces = demo_section::demo_surfaces(100, 100);
    let mut files = Vec::new();
    for (i, s) in surfaces.iter().enumerate() {
        let path = dir.join(format!(
            "{} {}.tif",
            t(lang, "Поверхность", "Surface"),
            i + 1
        ));
        let data = s.data.iter().map(|z| *z as f32).collect::<Vec<_>>();
        geotiff::write_like(&path, &grid, &data, NODATA)?;
        files.push(path);
    }
    let features=demo_section::demo_section_lines().into_iter().map(|(name,points)|{
        let coords=points.into_iter().map(|(u,v)|[x+u*cell,y+v*cell]).collect::<Vec<_>>();
        json!({"type":"Feature","properties":{"name":name},"geometry":{"type":"LineString","coordinates":coords}})
    }).collect::<Vec<_>>();
    for path in &files {
        add_raster(host, path)?;
    }
    let label = t(lang, "Линии демо-разреза", "Demo section lines");
    host.call("host.addLayer",json!({"name":label,"geojson":{"type":"FeatureCollection","features":features,"crs":{"type":"name","properties":{"name":format!("EPSG:{epsg}")}}}}))?;
    let msg = t(
        lang,
        "Добавлены шесть поверхностей и три линии разреза.",
        "Added six surfaces and three section lines.",
    );
    Ok(json!({"report":msg,"messages":[msg],"files":files}))
}
