//! File-based workflows, with no external processing provider.
use crate::{
    geotiff::{self, Grid},
    raster_cmd::run_dir,
};
use serde_json::{Value as J, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
mod beds;
mod geostat;
mod rings;
mod river;
mod sections;
mod support;
type Res<T> = Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn path<'a>(p: &'a J, key: &str) -> Res<&'a Path> {
    p[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(Path::new)
        .ok_or_else(|| format!("Missing {key}"))
}
fn number(p: &J, k: &str, default: f64, min: f64, max: f64) -> Res<f64> {
    let n = p[k].as_f64().unwrap_or(default);
    if !(min..=max).contains(&n) {
        return Err(format!("{k}: {min} … {max}"));
    }
    Ok(n)
}
fn grid(file: &Path) -> Res<Grid> {
    let g = geotiff::read(file)?;
    if !g.is_north_up() || matches!(g.epsg(), Some(4326 | 4258 | 4269 | 4284 | 4979)) {
        return Err("Use a projected north-up GeoTIFF in metres".into());
    }
    Ok(g)
}
fn demo_grid(w: usize, h: usize, cell: f64) -> Grid {
    let mut g = Grid::from_geotransform(w, h, 500000., 6500000. - cell * h as f64, cell);
    g.set_utm(32640);
    g
}
fn raster(file: PathBuf, g: &Grid, z: &[f64]) -> Res<PathBuf> {
    if z.len() != g.z.len() {
        return Err("Unexpected grid size".into());
    }
    let values = z
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            if g.mask[i] || !v.is_finite() {
                -9999.
            } else {
                v as f32
            }
        })
        .collect::<Vec<_>>();
    if values.iter().any(|v| !v.is_finite()) {
        return Err("Raster value outside Float32 range".into());
    }
    geotiff::write_like(&file, g, &values, -9999.)?;
    Ok(file)
}
fn csv_rows(file: &Path, keys: &[&str]) -> Res<Vec<Vec<f64>>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_path(file)
        .map_err(err)?;
    let names = reader.headers().map_err(err)?;
    let indices = keys
        .iter()
        .map(|k| {
            names
                .iter()
                .position(|v| v.eq_ignore_ascii_case(k))
                .ok_or_else(|| format!("Missing CSV field {k}"))
        })
        .collect::<Res<Vec<_>>>()?;
    let mut rows = Vec::new();
    for (i, row) in reader.records().enumerate() {
        let row = row.map_err(err)?;
        rows.push(
            indices
                .iter()
                .map(|&j| {
                    row[j]
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| format!("Invalid number in row {}, column {}", i + 2, j + 1))
                })
                .collect::<Res<Vec<_>>>()?,
        );
    }
    if rows.is_empty() {
        return Err("Empty CSV".into());
    }
    Ok(rows)
}
fn geo(file: PathBuf, features: Vec<J>, epsg: Option<u16>) -> Res<PathBuf> {
    let mut fc = json!({"type":"FeatureCollection","features":features});
    if let Some(id) = epsg {
        fc["crs"] = json!({"type":"name","properties":{"name":format!("EPSG:{id}")}});
    }
    fs::write(&file, serde_json::to_vec(&fc).map_err(err)?).map_err(err)?;
    Ok(file)
}
pub(crate) fn run(id: &str, p: &J) -> Res<J> {
    let dir = run_dir(id)?;
    let files = match id {
        "geo-support" => support::run(p, &dir)?,
        id if id.starts_with("geo-") => geostat::run(id, p, &dir)?,
        id if id.starts_with("drawing-") || id == "profile-grade" => sections::run(id, p, &dir)?,
        "circle-votes" => rings::run(p, &dir)?,
        "terrain-example" => {
            let w = number(p, "cols", 300., 10., 3000.)? as usize;
            let h = number(p, "rows", 300., 10., 3000.)? as usize;
            let g = demo_grid(w, h, number(p, "cell", 30., 0.01, 10000.)?);
            let z = crate::topo_ext::demo_terrain(h, w);
            vec![raster(dir.join("relief.tif"), &g, &z)?]
        }
        "beds-example" | "beds-build" | "beds-correct" => beds::run(id, p, &dir)?,
        "river-example" | "river-rating" | "river-flood" => river::run(id, p, &dir)?,
        _ => return Err(format!("Unknown workflow {id}")),
    };
    Ok(json!({"messages":files}))
}
