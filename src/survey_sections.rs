use crate::section::interpolate_polyline;
use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
struct Survey {
    samples: Vec<(f64, f64)>,
    km: Option<f64>,
    properties: serde_json::Map<String, J>,
}
fn field<'a>(row: &'a J, explicit: &J, defaults: &[&str]) -> &'a J {
    if let Some(key) = explicit.as_str().filter(|s| !s.is_empty()) {
        return &row[key];
    }
    row.as_object()
        .and_then(|obj| defaults.iter().find_map(|k| obj.get(*k)))
        .unwrap_or(&J::Null)
}
fn number(v: &J) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|v| v.is_finite())
}
fn name(v: &J) -> Option<String> {
    match v {
        J::String(s) => Some(s.trim().to_owned()),
        J::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
const NAMES: &[&str] = &["sec", "section", "створ", "name"];

pub(crate) fn run(host: &mut dyn Call, p: &J, lang: Lang) -> Result<J, String> {
    let data = if let Some(file) = p["file"].as_str().filter(|s| !s.is_empty()) {
        let delimiter = if p["semicolon"].as_bool().unwrap_or(false) {
            b';'
        } else {
            b','
        };
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .trim(csv::Trim::All)
            .from_path(file)
            .map_err(|e| e.to_string())?;
        let headers = reader.headers().map_err(|e| e.to_string())?.clone();
        let features = reader
            .records()
            .map(|record| {
                let record = record.map_err(|err| err.to_string())?;
                let properties = headers
                    .iter()
                    .zip(record.iter())
                    .map(|(k, v)| (k.to_owned(), json!(v)))
                    .collect::<serde_json::Map<_, _>>();
                Ok(json!({"properties":properties}))
            })
            .collect::<Result<Vec<J>, String>>()?;
        json!({"features":features})
    } else {
        let table = p["table"]
            .as_str()
            .ok_or("Select a survey layer or enter a CSV path")?;
        host.call("host.features", json!({"layer":table}))?
    };
    let rows = data["features"].as_array().ok_or("Invalid survey table")?;
    let mut groups = BTreeMap::<String, Survey>::new();
    for row in rows {
        let a = &row["properties"];
        let Some(d) = number(field(
            a,
            &p["dist_field"],
            &["dist", "d", "расстояние", "x"],
        )) else {
            continue;
        };
        let Some(z) = number(field(a, &p["elev_field"], &["elev", "z", "отметка", "h"]))
        else {
            continue;
        };
        let sec = name(field(a, &p["section_field"], NAMES)).unwrap_or_else(|| "1".into());
        let entry = groups.entry(sec).or_default();
        entry.samples.push((d, z));
        if entry.km.is_none() {
            entry.km = number(field(a, &p["km_field"], &["km", "chainage", "километраж"]));
        }
        for key in ["div_l", "div_r", "n_left", "n_channel", "n_right", "slope"] {
            if let Some(v) = number(&a[key]) {
                entry.properties.entry(key).or_insert(json!(v));
            }
        }
    }
    let mut lines = HashMap::new();
    let crs = if let Some(layer) = p["lines"].as_str().filter(|s| !s.is_empty()) {
        let fc = host.call("host.features", json!({"layer":layer,"crs":"layer"}))?;
        if fc["crs"].is_null() {
            return Err("Section lines require a projected metric CRS".into());
        }
        for f in fc["features"]
            .as_array()
            .ok_or("Invalid section line layer")?
        {
            let key = name(field(&f["properties"], &p["line_field"], NAMES))
                .or_else(|| name(&f["id"]))
                .or_else(|| name(&f["row"]))
                .unwrap_or_default();
            if f["geometry"]["type"] != "LineString" {
                continue;
            }
            let vertices = f["geometry"]["coordinates"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| Some((v[0].as_f64()?, v[1].as_f64()?)))
                .collect::<Vec<_>>();
            if vertices.len() < 2 {
                continue;
            }
            let mut distances = vec![0.];
            let mut total = 0.;
            for w in vertices.windows(2) {
                total += (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
                distances.push(total);
            }
            if total > 0.
                && lines
                    .insert(key.clone(), (vertices, distances, total))
                    .is_some()
            {
                return Err(format!("Duplicate section line {key}"));
            }
        }
        fc["crs"].clone()
    } else {
        let epsg = p["epsg"].as_u64().unwrap_or(32640);
        if !((32601..=32660).contains(&epsg) || (32701..=32760).contains(&epsg)) {
            return Err("Choose a WGS 84 UTM EPSG code".into());
        }
        json!({"type":"name","properties":{"name":format!("EPSG:{epsg}")}})
    };
    let value = |k: &str, d: f64| p[k].as_f64().unwrap_or(d);
    let (sin, cos) = value("azimuth", 90.).to_radians().sin_cos();
    let (x, y, spacing) = (
        value("x", 500000.),
        value("y", 6500000.),
        value("spacing", 500.),
    );
    if spacing < 1. {
        return Err("Section spacing must be at least one metre".into());
    }
    let km0 = groups.values().filter_map(|v| v.km).min_by(f64::total_cmp);
    let (mut skipped, mut schematic, mut clipped) = (0, 0, 0);
    let mut features = Vec::new();
    for (i, (key, mut survey)) in groups.into_iter().enumerate() {
        survey
            .samples
            .sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let Some(&(d0, _)) = survey.samples.first() else {
            continue;
        };
        let width = survey.samples.last().map_or(0., |p| p.0 - d0);
        if width <= 0. {
            skipped += 1;
            continue;
        }
        let ds = survey.samples.iter().map(|v| v.0 - d0).collect::<Vec<_>>();
        let xy = if let Some((v, d, len)) = lines.get(&key) {
            clipped += ds.iter().filter(|&&d| d > *len + 1e-6).count();
            interpolate_polyline(v, d, &ds)
        } else {
            schematic += 1;
            let offset = survey
                .km
                .zip(km0)
                .map_or(i as f64 * spacing, |(a, b)| (a - b) * 1000.);
            ds.iter()
                .map(|d| {
                    (
                        x + cos * offset + sin * (d - width / 2.),
                        y - sin * offset + cos * (d - width / 2.),
                    )
                })
                .collect()
        };
        let coordinates = xy
            .into_iter()
            .zip(survey.samples.iter())
            .map(|((x, y), &(_, z))| [x, y, z])
            .collect::<Vec<_>>();
        survey.properties.insert("sec".into(), json!(key));
        survey.properties.insert("km".into(), json!(survey.km));
        survey
            .properties
            .insert("npt".into(), json!(coordinates.len()));
        survey.properties.insert(
            "landxml_z".into(),
            json!(json!(coordinates.iter().map(|p| p[2]).collect::<Vec<_>>()).to_string()),
        );
        features.push(json!({"type":"Feature","geometry":{"type":"LineString","coordinates":coordinates},"properties":survey.properties}));
    }
    if features.is_empty() {
        return Err("No sections with at least two distinct stations".into());
    }
    let count = features.len();
    let (title, report) = match lang {
        Lang::Ru => (
            "Створы из таблицы",
            format!(
                "Створов: {count}, схематичных: {schematic}, пропущено: {skipped}, промеров за концом линии: {clipped}"
            ),
        ),
        Lang::En => (
            "Sections from survey table",
            format!(
                "Sections: {count}, schematic: {schematic}, skipped: {skipped}, samples beyond line end: {clipped}"
            ),
        ),
    };
    host.call(
        "host.addLayer",
        json!({"name":title,"geojson":{"type":"FeatureCollection","features":features,"crs":crs}}),
    )?;
    Ok(json!({"report":report,"messages":[report]}))
}
