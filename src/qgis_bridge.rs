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
    "snap-elevations-qgis",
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

pub(crate) fn form_parameters(id: &str, values: &J) -> Result<J, String> {
    let manifest = crate::product::command_catalog()?;
    let fields = manifest["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|command| command["id"] == id)
        .and_then(|command| command["form"].as_array())
        .ok_or("QGIS form is missing.")?;
    let mut params = serde_json::Map::new();
    for field in fields {
        let Some(name) = field["name"].as_str() else {
            continue;
        };
        if let Some(key) = name.strip_prefix("file_") {
            if let Some(text) = values[name]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let path = Path::new(text);
                if !path.is_absolute() || !path.is_file() {
                    return Err(format!("{}: {}", field["label"], text));
                }
                params.insert(key.to_ascii_uppercase(), json!(path));
            }
            continue;
        }
        let Some(key) = name.strip_prefix("q_") else {
            continue;
        };
        let value = &values[name];
        if value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()) {
            continue;
        }
        let value = match field["kind"].as_str() {
            Some("lineLayer" | "rasterLayer" | "vectorLayer" | "pointLayer" | "polygonLayer") => {
                json!({"layer":value, "raster":field["kind"] == "rasterLayer"})
            }
            Some("choice") => {
                let index = field["choices"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .position(|choice| choice == value)
                    .ok_or_else(|| format!("Unknown choice for {}.", field["label"]))?;
                json!(index)
            }
            Some("text") if field["help"].as_str() == Some("Enter a JSON array.") => {
                let items: J = serde_json::from_str(value.as_str().unwrap_or_default())
                    .map_err(|e| format!("{}: {e}", field["label"]))?;
                if !items.is_array() {
                    return Err(format!("{}: expected a JSON array.", field["label"]));
                }
                items
            }
            _ => value.clone(),
        };
        params.insert(key.to_ascii_uppercase(), value);
    }
    let layer_list = match id {
        "processing-lineament-extract" => Some(("NATURAL", "more_natural")),
        "processing-lineament-merge" => Some(("ADDITIONAL", "more_additional")),
        _ => None,
    };
    if let Some((key, extra)) = layer_list {
        let mut layers: Vec<J> = params.remove(key).into_iter().collect();
        if let Some(text) = values[extra].as_str() {
            for entry in text.split([';', '\n']).map(str::trim).filter(|s| !s.is_empty()) {
                let path = Path::new(entry);
                if path.is_absolute() {
                    if !path.is_file() {
                        return Err(format!("{key}: {entry}"));
                    }
                    layers.push(json!(entry));
                } else {
                    layers.push(json!({"layer": entry, "raster": false}));
                }
            }
        }
        if !layers.is_empty() {
            params.insert(key.into(), J::Array(layers));
        }
    }
    if id == "processing-lineament-compare" {
        let mut others = Vec::new();
        if let Some(J::String(paths)) = params.remove("OTHERS") {
            for path in paths.split([';', '\n']).map(str::trim).filter(|s| !s.is_empty()) {
                if !Path::new(path).is_absolute() || !Path::new(path).is_file() {
                    return Err(format!("OTHERS: {path}"));
                }
                others.push(json!(path));
            }
        }
        for key in ["extra_network", "extra_network2"] {
            if let Some(layer) = values[key].as_str().filter(|s| !s.trim().is_empty()) {
                if values["q_input"] == layer && values["file_input"].as_str().unwrap_or("").is_empty() {
                    return Err("Select a different comparison layer / Выберите другой горизонт".into());
                }
                let item = json!({"layer":layer, "raster":false});
                if !others.contains(&item) { others.push(item); }
            }
        }
        if others.is_empty() {
            return Err("Select a comparison network / Выберите сеть другого горизонта".into());
        }
        params.insert("OTHERS".into(), J::Array(others));
    }
    Ok(J::Object(params))
}

pub(crate) fn python_home(root: &Path) -> Result<PathBuf, String> {
    fs::read_dir(root.join("apps"))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("Python"))
        })
        .filter(|path| path.join("Lib/encodings").is_dir())
        .max()
        .ok_or_else(|| "Python runtime not found under QGIS apps".to_owned())
}

pub(crate) fn find_qgis() -> Result<PathBuf, String> {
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
    let mut args = json!({"layer":layer,"path":path});
    if raster && !value["band"].is_null() {
        let band = value["band"]
            .as_f64()
            .filter(|&band| band > 0.0 && band.fract() == 0.0 && band <= f64::from(u32::MAX))
            .map(|band| band as u32)
            .ok_or("Raster band must be a positive integer.")?;
        args["band"] = json!(band);
    }
    host.call(op, args)?;
    *value = json!(path);
    Ok(())
}

pub(crate) fn run_file_form(
    algorithm: &str,
    tool: &rustgis_kit::catalog::Tool,
    values: &J,
    lang: Lang,
) -> Result<(J, Vec<String>), String> {
    struct Files;
    impl Call for Files {
        fn call(&mut self, op: &str, _: J) -> Result<J, String> {
            Err(format!("Unexpected host call in file form: {op}"))
        }
    }
    let mut params = serde_json::Map::new();
    for field in &tool.params {
        if let Some(value) = values.get(&field.key).or(field.default.as_ref()) {
            params.insert(field.key.clone(), value.clone());
        }
    }
    let reply = run_inner(
        &mut Files,
        algorithm,
        &json!({"parameters":params, "add_outputs":false}),
        lang,
        true,
    )?;
    let mut rows = Vec::new();
    for output in reply["outputs"].as_array().into_iter().flatten() {
        let label = output["label"].as_str().or(output["key"].as_str());
        rows.push(json!({"values":{"result":label, "path":output["path"]}}));
    }
    for (key, value) in reply["values"].as_object().into_iter().flatten() {
        rows.push(json!({"values":{"result":key, "value":value}}));
    }
    let messages = reply["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(J::as_str)
        .map(str::to_owned)
        .collect();
    Ok((
        json!({"FILES":{"name":tool.display_name(lang),"geometry":"none","features":rows}}),
        messages,
    ))
}

pub(crate) fn run(host: &mut dyn Call, id: &str, p: &J, lang: Lang) -> Result<J, String> {
    run_inner(host, id, p, lang, false)
}

fn supports_section_z(version: &str) -> bool {
    let mut parts = version.split('.');
    match (parts.next(), parts.next()) {
        (Some(major), Some(minor)) => matches!(
            (major.parse::<u32>(), minor.parse::<u32>()),
            (Ok(1..), Ok(_)) | (Ok(0), Ok(13..))
        ),
        _ => false,
    }
}

fn run_inner(
    host: &mut dyn Call,
    id: &str,
    p: &J,
    lang: Lang,
    file_form: bool,
) -> Result<J, String> {
    let root = find_qgis()?;
    let lineaments = id.starts_with("processing-lineament-");
    let plugin_parent = env::var_os("ISOLINER_QGIS_PLUGIN_PARENT")
        .map(PathBuf::from)
        .or_else(|| {
            let config = PathBuf::from(env::var_os("LOCALAPPDATA")?)
                .join("IsolinerRustGIS/qgis-plugin-parent.txt");
            fs::read_to_string(config)
                .ok()
                .map(|value| PathBuf::from(value.trim().trim_start_matches('﻿')))
        })
        .filter(|p| !lineaments || p.join("grid_isolines/lineaments.py").is_file())
        .or_else(|| {
            let base = PathBuf::from(env::var_os("APPDATA")?).join("QGIS");
            ["QGIS4", "QGIS3"].iter().map(|v| base.join(v).join("profiles/default/python/plugins"))
                .find(|p| p.join("grid_isolines/provider.py").is_file()
                    && (!lineaments || p.join("grid_isolines/lineaments.py").is_file()))
        })
        .ok_or(if lineaments { "Install QGIS and Isoliner 5.13.67+ / Установите QGIS и Изолайнер 5.13.67 или новее" }
               else { "Cannot locate the QGIS plugin directory" })?;
    if !plugin_parent.join("grid_isolines/provider.py").is_file() {
        return Err("Install Isoliner in QGIS or set ISOLINER_QGIS_PLUGIN_PARENT".into());
    }
    let prefix = root.join("apps/qgis");
    let dir = run_dir(id)?;
    let from_form = (p["parameters"].is_null()
        || p["parameters"]
            .as_str()
            .is_some_and(|s| s.trim().is_empty()))
        && p.as_object().is_some_and(|obj| {
            obj.keys()
                .any(|key| key.starts_with("q_") || key.starts_with("file_") || matches!(key.as_str(), "more_natural" | "more_additional"))
        });
    let mut params = match &p["parameters"] {
        J::String(s) if !s.trim().is_empty() => {
            serde_json::from_str::<J>(s).map_err(|e| e.to_string())?
        }
        J::Object(_) => p["parameters"].clone(),
        J::Null | J::String(_) if from_form || lineaments => form_parameters(id, p)?,
        J::Null | J::String(_) => J::Null,
        _ => return Err("Parameters must be a JSON object".into()),
    };
    if !params.is_null() && !params.is_object() {
        return Err("Parameters must be a JSON object".into());
    }
    if let Some(obj) = params.as_object_mut() {
        let mut seq = 0;
        let algorithm = id.strip_prefix("processing-").unwrap_or(id);
        let bands: &[(&str, &str)] = match algorithm {
            "composition-on-section" => &[
                ("TOP", "TOP_BAND"),
                ("BOTTOM", "BOTTOM_BAND"),
                ("COMP", "COMP_BAND"),
            ],
            "exceedance-probability" => &[("ESTIMATE", "BAND_EST"), ("STDERR", "BAND_SE")],
            "raster-to-isolines" | "lineament-shade" | "lineament-rings" => &[("INPUT", "BAND")],
            "lineament-extract" => &[("INPUT", "BAND"), ("SECOND", "BAND2")],
            "box-counting" | "fractal-dimension" => &[("RASTER", "BAND")],
            "kriging-external-drift" => &[("DRIFT_RASTER", "DRIFT_BAND")],
            _ => &[],
        };
        if algorithm == "lineament-extract" && obj.contains_key("SECOND_LINES")
            && !obj.contains_key("SECOND") && obj.get("INPUT").is_some_and(|v| v["raster"] == true) {
            obj.insert("SECOND".to_owned(), obj["INPUT"].clone());
        }
        for &(input, band) in bands {
            if obj
                .get(input)
                .is_some_and(|raster| raster["layer"].is_string() && raster["raster"] == true)
            {
                let selected = obj.get(band).filter(|band| !band.is_null()).cloned();
                if let Some(raster) = obj.get_mut(input) {
                    if let Some(selected) = selected {
                        raster["band"] = selected;
                    }
                }
                obj.insert(band.to_owned(), json!(1));
            }
        }
        for value in obj.values_mut() {
            bind(host, value, &dir, &mut seq)?;
        }
    }
    let request = dir.join("request.json");
    let response = dir.join("response.json");
    let script = dir.join("worker.py");
    let stem = id.strip_prefix("processing-").unwrap_or(id);
    let algorithm = stem.strip_suffix("-qgis").unwrap_or(stem).replace('-', "_");
    let show_sections = matches!(algorithm.as_str(), "section_along_line" | "drillholes_on_section")
        && p["add_outputs"].as_bool().unwrap_or(true);
    if show_sections {
        fs::write(dir.join("section_vectors.py"), include_str!("section_vectors.py")).map_err(|e| e.to_string())?;
    }
    let payload = json!({"algorithm":algorithm,"directory":dir,"plugin_parent":plugin_parent,"params":params,"project":p["project"],"form":from_form || file_form || lineaments,"file_form":file_form, "show_sections":show_sections, "overpass_endpoints":crate::topobase::ENDPOINTS});
    fs::write(&request, payload.to_string()).map_err(|e| e.to_string())?;
    fs::write(&script, include_str!("qgis_worker.py")).map_err(|e| e.to_string())?;
    let python_home = python_home(&root)?;
    let path = env::join_paths(
        [
            prefix.join("bin"),
            root.join("apps/qt6/bin"),
            root.join("bin"),
            python_home.join("Scripts"),
        ]
        .into_iter()
        .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
    )
    .map_err(|e| e.to_string())?;
    let qt = env::join_paths([prefix.join("qtplugins"), root.join("apps/qt6/plugins")])
        .map_err(|e| e.to_string())?;
    let exec = Command::new(root.join("bin/python.exe"))
        .args([&script, &request, &response])
        .env("PATH", path)
        .env("QGIS_PREFIX_PATH", &prefix)
        .env("QT_PLUGIN_PATH", qt)
        .env("QT_QPA_PLATFORM", "offscreen")
        .env("PYTHONPATH", prefix.join("python"))
        .env("PYTHONHOME", python_home)
        .env("OSGEO4W_ROOT", &root)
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
    if from_form && !outputs.is_empty() {
        lines.retain(|line| !line.starts_with("Results: {"));
    }
    for item in &mut outputs {
        if item["engineering_section"] == true && !file_form
            && host.call("host.info", json!({})).ok().is_some_and(|info| {
                info["rustgis"].as_str().is_some_and(supports_section_z)
            })
            && host.call("info.project", json!({"includeFields":false})).ok()
                .is_some_and(|info| info["coordinateSystem"]["crs"] == "ENGINEERING")
        {
            item["importable"] = json!(true);
            item["reason"] = J::Null;
        }
        let Some(path) = item["path"].as_str() else {
            continue;
        };
        let key = item["key"].as_str().unwrap_or("");
        let label = if from_form {
            item["label"].as_str().unwrap_or(key)
        } else {
            key
        };
        lines.push(format!("{label} — {path}"));
        if let Some(reason) = item["reason"].as_str() {
            lines.push(format!("{label}: {reason}"));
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
    let mut maps = Vec::new();
    let existing_maps = if show_sections && algorithm == "drillholes_on_section" {
        host.call("info.project", json!({"includeFields":false}))?["maps"].clone()
    } else {
        J::Null
    };
    for section in result["section_vectors"].as_array().into_iter().flatten() {
        let name = section["name"].as_str().unwrap_or("Section");
        let frame = section["frame"].as_str();
        let map_name = frame.map_or_else(|| name.to_owned(), |id| format!("{name} · {id}"));
        // map.new appends a number if 4.01 has built this frame more than once.
        let previous = existing_maps.as_array().and_then(|names| names.iter().rev()
            .filter_map(J::as_str).find(|n| frame.is_some() && n.strip_prefix(&map_name)
                .is_some_and(|suffix| suffix.bytes().all(|c| c.is_ascii_digit()))));
        let map = if let Some(previous) = previous {
            host.call("map.activate", json!({"name":previous}))?;
            json!({"name":previous})
        } else {
            let map = host.call("map.new", json!({"name":map_name}))?;
            host.call("map.basemap", json!({"name":"blank"}))?;
            host.call("map.projection", json!({"type":"mercator"}))?;
            host.call("map.graticule", json!({"on":false}))?;
            map
        };
        let mut visible = Vec::new();
        for part in section["parts"].as_array().into_iter().flatten() {
            let key = part["key"].as_str().unwrap_or("");
            let (ru, en) = match key {
                "OUTPUT_2D" => ("Пласты", "Beds"),
                "OUTPUT_SURF" => ("Поверхности", "Surfaces"),
                "OUTPUT_AXES" => ("Оси", "Axes"),
                "OUTPUT_CORNERS" => ("Угловые точки", "Corner points"),
                "OUTPUT_CORNERS_V" => ("Угловые вертикали", "Corner verticals"),
                "OUTPUT_TABLE" => ("Таблица углов", "Corner table"),
                "OUTPUT" => ("Интервалы", "Intervals"),
                "OUTPUT_STICKS" => ("Стволы", "Borehole traces"),
                "OUTPUT_LABELS" => ("Устья", "Collars"),
                "OUTPUT_ANCHORS" => ("Точки подписей", "Label anchors"),
                _ => continue,
            };
            let name = match lang { Lang::Ru => ru, Lang::En => en };
            let added = host.call("layer.addData", json!({"name":name,"path":part["path"]}))?;
            let layer = &added["layer"];
            if key == "OUTPUT_2D" {
                host.call("layer.symbolBy", json!({"layer":layer,"fill":"color","strokeWidth":"0.4"}))?;
                visible.push(layer.clone());
            } else if key == "OUTPUT_SURF" {
                host.call("layer.symbolBy", json!({"layer":layer,"stroke":"'#485466'","strokeWidth":"1"}))?;
                visible.push(layer.clone());
            } else if key == "OUTPUT" || key == "OUTPUT_STICKS" {
                let (stroke, width) = if key == "OUTPUT" {
                    (part["color_field"].as_str().unwrap_or("ccolor"), "3")
                } else {
                    ("'#374151'", "5")
                };
                host.call("layer.symbolBy", json!({"layer":layer,"stroke":stroke,"strokeWidth":width}))?;
                visible.push(layer.clone());
            } else if matches!(key, "OUTPUT_LABELS" | "OUTPUT_ANCHORS") {
                host.call("layer.visibility", json!({"layer":layer,"visible":false}))?;
            } else {
                visible.push(layer.clone());
            }
        }
        if previous.is_none() && !visible.is_empty() {
            host.call("layer.zoomTo", json!({"layer":visible}))?;
        }
        maps.push(json!({"name":map["name"], "active":visible.last(),"origin":section["origin"]}));
    }
    if let Some(first) = maps.first() {
        host.call("layout.close", json!({}))?;
        host.call("map.activate", json!({"name":first["name"]}))?;
        if !first["active"].is_null() {
            host.call("layer.select", json!({"layer":first["active"]}))?;
        }
        let label = match lang { Lang::Ru => "Открыта карта разреза", Lang::En => "Opened section map" };
        lines.push(format!("{label}: {}", first["name"].as_str().unwrap_or("4.02")));
    }
    let values = &result["values"];
    if let Some(values) = values.as_object() {
        for (label, value) in values {
            lines.push(format!("{label} = {value}"));
        }
    }
    let mut answer = json!({"outputs":outputs,"values":values,"report":lines.join("\n"),"messages":lines});
    if show_sections {
        answer["maps"] = json!(maps);
    }
    Ok(answer)
}

#[cfg(test)]
mod form_tests {
    use super::form_parameters;
    use serde_json::json;

    #[test]
    fn engineering_import_requires_native_z_support() {
        for version in ["", "unknown", "0.9.0", "0.12.9"] {
            assert!(!super::supports_section_z(version));
        }
        for version in ["0.13.0", "0.14.1", "1.0.0"] {
            assert!(super::supports_section_z(version));
        }
    }

    #[test]
    fn multilayer_inputs_keep_order_and_export_project_layers() -> Result<(), String> {
        let file = std::fs::canonicalize("Cargo.toml").unwrap();
        for (id, key) in [("extract", "natural"), ("merge", "additional")] {
            let id = format!("processing-lineament-{id}");
            let values = json!({
                format!("q_{key}"): "Primary",
                format!("more_{key}"): format!("Second; {}\nThird", file.display())
            });
            let params = form_parameters(&id, &values)?;
            assert_eq!(params[&key.to_uppercase()], json!([
                {"layer":"Primary","raster":false}, {"layer":"Second","raster":false},
                file, {"layer":"Third","raster":false}
            ]));
            assert!(form_parameters(&id, &json!({
                format!("more_{key}"): file.join("missing")
            })).is_err());
        }
        Ok(())
    }

    #[test]
    fn lineament_options_reach_processing_with_native_types() -> Result<(), String> {
        assert_eq!(
            form_parameters("processing-lineament-extract", &json!({"q_weak_pct": 60}))?,
            json!({"WEAK_PCT": 60})
        );
        for observed in [false, true] {
            assert_eq!(
                form_parameters("processing-lineament-merge", &json!({"q_observed": observed}))?,
                json!({"OBSERVED": observed})
            );
        }
        Ok(())
    }
}
