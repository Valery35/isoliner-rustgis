// Copyright (C) 2026 ООО «Информ++».
// SPDX-License-Identifier: Apache-2.0

use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const GEDTM: &str = "https://s3.opengeohub.org/global/edtm/gedtm_rf_m_30m_s_20060101_20151231_go_epsg.4326.3855_v20250611.tif";
const GEM_ROOT: &str = "https://storage.googleapis.com/climate-and-sustainability/gem-15/";

/// В desktop host API чтение COG ставится в очередь. CLI отдаёт готовое окно.
fn window(
    url: &str,
    bounds: [f64; 4],
    path: &Path,
    project: Option<(i32, f64)>,
) -> Result<(), String> {
    let installed = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|dir| dir.join("Programs/RustGIS/rustgis-cli.exe"));
    let cli = std::env::var_os("ISOLINER_RUSTGIS_CLI")
        .map(PathBuf::from)
        .or_else(|| installed.filter(|path| path.is_file()))
        .unwrap_or_else(|| PathBuf::from("rustgis-cli"));
    let input = json!({"url":url,"cog":true,"bbox":bounds,"name":"DEM window"});
    let output_command = if let Some((epsg, cell)) = project {
        let output = json!({"layer":"DEM window","crs":epsg,"cellSize":cell,
            "extent":bounds,"resampling":"bilinear","path":path});
        format!("raster.project={output}")
    } else {
        let output = json!({"layer":"DEM window","path":path});
        format!("share.exportRaster={output}")
    };
    let output = Command::new(cli)
        .args([
            "run",
            "--cmd",
            &format!("layer.addUrl={input}"),
            "--cmd",
            &output_command,
        ])
        .output()
        .map_err(|e| format!("Could not run rustgis-cli: {e}"))?;
    if !output.status.success() || !path.is_file() {
        return Err(format!(
            "Could not read the DEM window: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

pub(super) fn gedtm(bounds: [f64; 4], dir: &Path) -> Result<PathBuf, String> {
    if let Ok(root) = crate::qgis_bridge::find_qgis() {
        let [west, south, east, north] = bounds;
        let path = dir.join("gedtm-metres.tif");
        // Read a bounded native-resolution window, including the cubic interpolation halo.
        super::project::check(
            super::project::gdal(&root, "gdal_translate.exe")
                .args([
                    "-q",
                    "-ot",
                    "Float32",
                    "-unscale",
                    "-a_nodata",
                    "-9999",
                    "-projwin",
                ])
                .args([west - 0.05, north + 0.05, east + 0.05, south - 0.05].map(|v| v.to_string()))
                .arg(format!("/vsicurl/{GEDTM}"))
                .arg(&path)
                .output()
                .map_err(|e| e.to_string())?,
        )?;
        return Ok(path);
    }
    let raw = dir.join("gedtm-raw.tif");
    window(GEDTM, bounds, &raw, None)?;
    let grid = crate::geotiff::read(&raw)?;
    // У зафиксированного выпуска GEDTM коэффициент масштаба 0,1. CLI отдаёт сырые значения.
    let data: Vec<_> = grid
        .z
        .iter()
        .zip(&grid.mask)
        .map(|(&z, &missing)| if missing { -9999.0 } else { (z * 0.1) as f32 })
        .collect();
    let path = dir.join("gedtm-metres.tif");
    crate::geotiff::write_like(&path, &grid, &data, -9999.0)?;
    let _ = fs::remove_file(raw);
    Ok(path)
}

pub(super) fn gem(
    bounds: [f64; 4],
    epsg: i32,
    cell: f64,
    band: &str,
    dir: &Path,
) -> Result<Vec<PathBuf>, String> {
    let [west, south, east, north] = bounds;
    let group = |v: i32| {
        let n = 10 * v.div_euclid(10);
        format!("{}{}", if n < 0 { 'm' } else { 'p' }, n.abs())
    };
    let tile = |v: i32| {
        if v < 0 {
            format!("m{}", -v)
        } else {
            v.to_string()
        }
    };
    let mut paths = Vec::new();
    for lat in south.floor() as i32..=(north - 1e-9).floor() as i32 {
        for lon in west.floor() as i32..=(east - 1e-9).floor() as i32 {
            let group = format!("{}_{}", group(lat), group(lon));
            let name = format!("w{}s{}", tile(lon), tile(lat));
            let url = format!("{GEM_ROOT}stac/gem-15/{group}/{name}/{name}.json");
            let response = Command::new("curl")
                .args([
                    "-fsSL",
                    "--max-time",
                    "30",
                    "--write-out",
                    "\n%{http_code}",
                    &url,
                ])
                .output()
                .map_err(|e| e.to_string())?;
            let body = String::from_utf8_lossy(&response.stdout);
            let (body, status) = body
                .rsplit_once('\n')
                .ok_or("Missing GEM-15 catalog status.")?;
            if status == "404" {
                continue;
            }
            if !response.status.success() {
                return Err(format!("GEM-15 catalog request returned HTTP {status}."));
            }
            let item: Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
            let asset = item["assets"][band]["href"]
                .as_str()
                .ok_or("Missing GEM-15 asset.")?;
            if !asset.starts_with(GEM_ROOT) {
                return Err("Unexpected GEM-15 asset address.".into());
            }
            let bounds = [
                west.max(lon as f64),
                south.max(lat as f64),
                east.min((lon + 1) as f64),
                north.min((lat + 1) as f64),
            ];
            let path = if let Ok(root) = crate::qgis_bridge::find_qgis() {
                let vrt = dir.join(format!("{name}.vrt"));
                super::project::check(
                    super::project::gdal(&root, "gdal_translate.exe")
                        .args(["-q", "-of", "VRT", "-b", "1"])
                        .arg(format!("/vsicurl/{asset}"))
                        .arg(&vrt)
                        .output()
                        .map_err(|e| e.to_string())?,
                )?;
                vrt
            } else {
                let local = dir.join(format!("{name}.tif"));
                window(asset, bounds, &local, Some((epsg, cell)))?;
                local
            };
            paths.push(path);
        }
    }
    if paths.is_empty() {
        return Err("GEM-15 has no tiles in the requested area.".into());
    }
    Ok(paths)
}
