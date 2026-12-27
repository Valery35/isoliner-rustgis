use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(crate) fn destination(params: &Value, key: &str) -> Option<PathBuf> {
    params[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "TEMPORARY_OUTPUT")
        .map(PathBuf::from)
}

/// Publish staged files only after all targets have been checked. Keep existing user files.
pub(crate) fn publish(files: &[(&Path, &Path)]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for &(source, target) in files {
        if !source.is_file() || !target.is_absolute() || target.exists() || !seen.insert(target) {
            return Err(format!(
                "Select a new absolute output path: {}",
                target.display()
            ));
        }
    }
    let mut created = Vec::new();
    let result = (|| -> io::Result<()> {
        for &(source, target) in files {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut input = fs::File::open(source)?;
            let mut output = fs::File::create_new(target)?;
            created.push(target);
            io::copy(&mut input, &mut output)?;
            output.sync_all()?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created {
            let _ = fs::remove_file(path);
        }
        return Err(error.to_string());
    }
    Ok(())
}

pub(crate) fn raster_target(params: &Value, key: &str, staged: &Path) -> Result<PathBuf, String> {
    let path = destination(params, key).unwrap_or_else(|| staged.to_owned());
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if !["tif", "tiff"]
        .iter()
        .any(|e| extension.eq_ignore_ascii_case(e))
    {
        return Err(format!("{key}: select a .tif or .tiff file"));
    }
    Ok(path)
}

pub(crate) fn vector_keys(name: &str) -> &'static [&'static str] {
    match name {
        "geophysprofiles"
        | "line_dimension"
        | "minkowski_dimension"
        | "plast_reference_template" => &["OUTPUT"],
        "contoursplit" => &["OUTPUT_BUILD", "OUTPUT_CHECK"],
        "fractal_demo" => &["OUT_RIVERS", "OUT_BASIN", "OUT_COAST"],
        "topobase_osm_tool" => &[
            "OUT_WATERCOURSES",
            "OUT_WATERBODIES",
            "OUT_PEAKS",
            "OUT_BREAKS",
            "OUT_COASTLINE",
        ],
        _ => &[],
    }
}

pub(crate) fn save_vectors(
    tool: &rustgis_kit::catalog::Tool,
    params: &Value,
    results: &Value,
    finished: &rustgis_kit::tool::Finished,
    lang: rustgis_kit::Lang,
) -> Result<Vec<PathBuf>, String> {
    let dir = crate::raster_cmd::run_dir("export")?;
    let mut files = Vec::new();
    for &key in vector_keys(&tool.name) {
        let Some(target) = destination(params, &key.to_ascii_lowercase()) else {
            continue;
        };
        if results.get(key).is_none() {
            continue;
        }
        let name = tool
            .param(key)
            .ok_or("Missing destination field")?
            .label
            .get(lang);
        let reply = &finished.reply["ok"];
        let item = reply["layers"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(reply["tables"].as_array().into_iter().flatten())
            .find(|layer| layer["name"].as_str() == Some(name))
            .ok_or_else(|| format!("Missing result: {name}"))?;
        let collection = finished
            .solids
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, fc)| fc)
            .unwrap_or(&item["geojson"]);
        let source = dir.join(format!("{key}.geojson"));
        fs::write(
            &source,
            serde_json::to_vec(collection).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let staged = stage_vector(
            &dir,
            key,
            &source,
            &target,
            results[key]["geometry"] == "none",
        )?;
        files.push((staged, target));
    }
    let copies: Vec<_> = files
        .iter()
        .map(|(s, t)| (s.as_path(), t.as_path()))
        .collect();
    publish(&copies)?;
    Ok(files.into_iter().map(|(_, t)| t).collect())
}

pub(crate) fn stage_vector(
    dir: &Path,
    key: &str,
    source: &Path,
    target: &Path,
    table: bool,
) -> Result<PathBuf, String> {
    let ext = target
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if ext.eq_ignore_ascii_case("geojson") {
        return Ok(source.to_owned());
    }
    if !ext.eq_ignore_ascii_case("gpkg") {
        return Err(format!("{key}: select a .gpkg or .geojson file"));
    }
    let path = dir.join(format!("{key}.gpkg"));
    let installed = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)
        .map(|dir| dir.join("Programs/RustGIS/rustgis-cli.exe"))
        .filter(|file| file.is_file());
    let cli = std::env::var_os("ISOLINER_RUSTGIS_CLI").map(PathBuf::from).or(installed).unwrap_or_else(|| "rustgis-cli".into());
    let mut cmd = std::process::Command::new(cli);
    #[cfg(windows)] {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let export = if table {"share.exportTable"} else {"share.exportLayer"};
    let result = cmd.args(["run","--no-plugins","--data"]).arg(source)
        .arg("--cmd").arg(format!("{export}={}",serde_json::json!({"path":path,"tableName":target.file_stem().and_then(|x|x.to_str())})))
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).into_owned());
    }
    Ok(path)
}
