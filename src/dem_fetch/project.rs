use rustgis_kit::Call;
use serde_json::{Value, json};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) fn gdal(root: &Path, tool: &str) -> Command {
    let mut cmd = Command::new(root.join("bin").join(tool));
    cmd.env("GDAL_DISABLE_READDIR_ON_OPEN", "EMPTY_DIR")
        .env("GDAL_HTTP_TIMEOUT", "40")
        .env("GDAL_HTTP_MAX_RETRY", "2")
        .env("GDAL_DATA", root.join("apps/gdal/share/gdal"))
        .env("PROJ_DATA", root.join("share/proj"));
    cmd
}

pub(super) fn check(output: std::process::Output) -> Result<String, String> {
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(super) fn project(
    root: &Path,
    paths: &[PathBuf],
    target: &Path,
    epsg: i32,
    cell: f64,
    bounds: [f64; 4],
    source: &str,
) -> Result<(), String> {
    let crs = format!("EPSG:{epsg}");
    let [west, south, east, north] = bounds;
    let mut perimeter = String::new();
    for i in 0..=32 {
        let t = f64::from(i) / 32.;
        let x = west + (east - west) * t;
        let y = south + (north - south) * t;
        perimeter.push_str(&format!(
            "{x} {south}\n{x} {north}\n{west} {y}\n{east} {y}\n"
        ));
    }
    let mut child = gdal(root, "gdaltransform.exe")
        .args(["-s_srs", "EPSG:4326", "-t_srs", &crs])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .ok_or("Missing GDAL stdin")?
        .write_all(perimeter.as_bytes())
        .map_err(|e| e.to_string())?;
    let text = check(child.wait_with_output().map_err(|e| e.to_string())?)?;
    let mut minx = f64::INFINITY;
    let mut miny = f64::INFINITY;
    let mut maxx = f64::NEG_INFINITY;
    let mut maxy = f64::NEG_INFINITY;
    for line in text.lines() {
        let mut v = line
            .split_whitespace()
            .filter_map(|s| s.parse::<f64>().ok());
        if let (Some(x), Some(y)) = (v.next(), v.next()) {
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
        }
    }
    if !(minx < maxx && miny < maxy) {
        return Err("Invalid projected extent".into());
    }
    let mut warp = gdal(root, "gdalwarp.exe");
    warp.args([
        "-q",
        "-of",
        "GTiff",
        "-ot",
        "Float32",
        "-r",
        "cubic",
        "-t_srs",
        &crs,
        "-tr",
        &cell.to_string(),
        &cell.to_string(),
        "-te",
    ])
    .args([minx, miny, maxx, maxy].map(|v| v.to_string()))
    .args([
        "-co",
        "COMPRESS=DEFLATE",
        "-co",
        "PREDICTOR=2",
        "-co",
        "TILED=YES",
        "-dstnodata",
        if matches!(source, "Mapzen" | "Copernicus GLO-30") {
            "-32768"
        } else {
            "-9999"
        },
    ]);
    if source == "Copernicus GLO-30" {
        warp.args(["-srcnodata", "-32768"]);
    }
    if paths.len() > 1 && source != "GEM-15" {
        let vrt = target.with_extension("vrt");
        check(
            gdal(root, "gdalbuildvrt.exe")
                .arg("-q")
                .arg(&vrt)
                .args(paths)
                .output()
                .map_err(|e| e.to_string())?,
        )?;
        warp.arg(vrt);
    } else {
        warp.args(paths);
    }
    check(warp.arg(target).output().map_err(|e| e.to_string())?)?;
    Ok(())
}

pub(super) fn add(
    host: &mut dyn Call,
    path: &Path,
    name: &str,
    epsg: i32,
) -> Result<Value, String> {
    let g = crate::geotiff::read(path)?;
    if g.mask.iter().all(|v| *v) {
        return Err("The requested area contains no elevation data.".into());
    }
    let mut added = host.call("layer.addData", json!({"path":path,"name":name}))?;
    added["crs"] = json!(format!("EPSG:{epsg}"));
    added["width"] = json!(g.width);
    added["height"] = json!(g.height);
    added["cellSize"] = json!([g.cell.0, g.cell.1]);
    added["corner"] = json!(g.origin());
    added["name"] = json!(name);
    added["bands"] = json!(1);
    Ok(added)
}
