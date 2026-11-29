use crate::raster_cmd::run_dir;
use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) const ALGORITHMS: &[&str] = &[
    "dem-download",
    "topobase-download",
    "topo-demo-relief",
    "categorical-indicator",
    "kriging-external-drift",
    "sgsim",
    "vardensity",
    "ikedkdemo",
    "section-along-line-qgis",
    "drillholes-on-section",
    "composition-on-section",
    "section-intersect-grids",
    "section-intersect-vectors",
    "section-intersect-tin",
    "section-project-objects",
    "section-unproject",
    "shaft-unwrap",
    "section-demo-qgis",
    "stack-demo",
    "stack-build",
    "stack-fix",
    "model-manifest-qgis",
    "rating-curve",
    "flood-extent",
    "demo-river",
    "landxml-read-qgis",
    "landxml-write-qgis",
];

fn find_qgis() -> Result<PathBuf, String> {
    if let Some(root) = env::var_os("ISOLINER_QGIS_ROOT") {
        let root = PathBuf::from(root);
        return root
            .join("bin/python.exe")
            .is_file()
            .then_some(root)
            .ok_or_else(|| "Invalid ISOLINER_QGIS_ROOT".into());
    }
    let mut roots = Vec::new();
    for base in [env::var_os("ProgramFiles"), env::var_os("ProgramW6432")]
        .into_iter()
        .flatten()
    {
        if let Ok(entries) = fs::read_dir(base) {
            roots.extend(
                entries
                    .flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("QGIS "))
                    .map(|e| e.path()),
            );
        }
    }
    roots.sort_by_key(|p| {
        p.file_name().map(|n| {
            n.to_string_lossy()
                .split(|c: char| !c.is_ascii_digit())
                .filter_map(|n| n.parse::<u32>().ok())
                .collect::<Vec<_>>()
        })
    });
    roots
        .into_iter()
        .rev()
        .find(|p| p.join("bin/python.exe").is_file())
        .ok_or_else(|| "Install QGIS or set ISOLINER_QGIS_ROOT".into())
}

fn bind(host: &mut dyn Call, value: &mut J, dir: &Path, seq: &mut usize) -> Result<(), String> {
    if let Some(a) = value.as_array_mut() {
        for item in a {
            bind(host, item, dir, seq)?;
        }
        return Ok(());
    }
    let Some(layer) = value["layer"].as_str() else {
        return Ok(());
    };
    let raster = value["raster"].as_bool().unwrap_or(false);
    let path = dir.join(format!(
        "input-{}.{}",
        *seq,
        if raster { "tif" } else { "gpkg" }
    ));
    *seq += 1;
    let op = if raster {
        "share.exportRaster"
    } else {
        "share.exportLayer"
    };
    host.call(op, json!({"layer":layer,"path":path}))?;
    *value = json!(path);
    Ok(())
}

pub(crate) fn run(host: &mut dyn Call, id: &str, p: &J, lang: Lang) -> Result<J, String> {
    let root = find_qgis()?;
    let plugin_parent = env::var_os("ISOLINER_QGIS_PLUGIN_PARENT")
        .map(PathBuf::from)
        .or_else(|| {
            let config = PathBuf::from(env::var_os("LOCALAPPDATA")?)
                .join("IsolinerRustGIS/qgis-plugin-parent.txt");
            fs::read_to_string(config)
                .ok()
                .map(|value| PathBuf::from(value.trim().trim_start_matches('﻿')))
        })
        .or_else(|| {
            env::var_os("APPDATA")
                .map(|p| PathBuf::from(p).join("QGIS/QGIS3/profiles/default/python/plugins"))
        })
        .ok_or("Cannot locate the QGIS plugin directory")?;
    if !plugin_parent.join("grid_isolines/provider.py").is_file() {
        return Err("Install Isoliner in QGIS or set ISOLINER_QGIS_PLUGIN_PARENT".into());
    }
    let prefix = root.join("apps/qgis");
    let dir = run_dir(id)?;
    let mut params = match &p["parameters"] {
        J::String(s) if !s.trim().is_empty() => {
            serde_json::from_str::<J>(s).map_err(|e| e.to_string())?
        }
        J::Object(_) => p["parameters"].clone(),
        J::Null | J::String(_) => J::Null,
        _ => return Err("Parameters must be a JSON object".into()),
    };
    if !params.is_null() && !params.is_object() {
        return Err("Parameters must be a JSON object".into());
    }
    if let Some(obj) = params.as_object_mut() {
        let mut seq = 0;
        for value in obj.values_mut() {
            bind(host, value, &dir, &mut seq)?;
        }
    }
    let request = dir.join("request.json");
    let response = dir.join("response.json");
    let script = dir.join("worker.py");
    let algorithm = id.strip_suffix("-qgis").unwrap_or(id).replace('-', "_");
    let payload = json!({"algorithm":algorithm,"directory":dir,"plugin_parent":plugin_parent,"params":params,"project":p["project"]});
    fs::write(&request, payload.to_string()).map_err(|e| e.to_string())?;
    fs::write(&script, include_str!("qgis_worker.py")).map_err(|e| e.to_string())?;
    let path = env::join_paths(
        [
            prefix.join("bin"),
            root.join("apps/qt6/bin"),
            root.join("bin"),
        ]
        .into_iter()
        .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
    )
    .map_err(|e| e.to_string())?;
    let qt = env::join_paths([prefix.join("qtplugins"), root.join("apps/qt6/plugins")])
        .map_err(|e| e.to_string())?;
    let python_home = fs::read_dir(root.join("apps"))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("Python"))
        })
        .filter(|path| path.join("Lib/encodings").is_dir())
        .max()
        .ok_or("Python runtime not found under QGIS apps")?;
    let exec = Command::new(root.join("bin/python.exe"))
        .args([&script, &request, &response])
        .env("PATH", path)
        .env("QGIS_PREFIX_PATH", &prefix)
        .env("QT_PLUGIN_PATH", qt)
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("PYTHONPATH", prefix.join("python"))
        .env("PYTHONHOME", python_home)
        .env("PYTHONUTF8", "1")
        .env("GDAL_DATA", root.join("apps/gdal/share/gdal"))
        .env("GDAL_DRIVER_PATH", root.join("apps/gdal/lib/gdalplugins"))
        .env("PROJ_DATA", root.join("share/proj"))
        .output()
        .map_err(|e| e.to_string())?;
    let raw = fs::read(&response).map_err(|_| {
        format!(
            "QGIS worker failed ({}): {}",
            exec.status,
            String::from_utf8_lossy(&exec.stderr)
                .chars()
                .take(2500)
                .collect::<String>()
        )
    })?;
    let result: J = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if let Some(error) = result["error"].as_str() {
        return Err(error.to_owned());
    }
    if let Some(schema) = result["schema"].as_array() {
        let mut lines=vec![match lang{
            Lang::Ru=>"Параметры QGIS. Передайте объект JSON с ключами из списка. Пустое поле показывает эту справку.",
            Lang::En=>"QGIS parameters. Pass a JSON object using the keys below. A blank field shows this reference.",
        }.to_owned()];
        for def in schema {
            lines.push(format!(
                "{} — {} [{}]{}",
                def["key"].as_str().unwrap_or(""),
                def["label"].as_str().unwrap_or(""),
                def["type"].as_str().unwrap_or(""),
                if def["output"] == true {
                    " (output)"
                } else {
                    ""
                }
            ));
        }
        return Ok(json!({"schema":schema,"report":lines.join("\n"),"messages":lines}));
    }
    let mut lines = result["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(J::as_str)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut outputs = result["outputs"].as_array().cloned().unwrap_or_default();
    for item in &mut outputs {
        let Some(path) = item["path"].as_str() else {
            continue;
        };
        lines.push(format!("{} — {path}", item["key"].as_str().unwrap_or("")));
        if let Some(reason) = item["reason"].as_str() {
            lines.push(format!("{}: {reason}", item["key"].as_str().unwrap_or("")));
        }
        if item["importable"] == true && p["add_outputs"].as_bool().unwrap_or(true) {
            match host.call("layer.addData", json!({"path":path})) {
                Ok(_) => {
                    item["added"] = json!(true);
                }
                Err(e) => {
                    lines.push(format!("RustGIS: {e}"));
                    item["added"] = json!(false);
                }
            }
        }
    }
    Ok(json!({"outputs":outputs,"report":lines.join("\n"),"messages":lines}))
}
