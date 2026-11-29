use crate::raster_cmd::run_dir;
use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};
use std::{fs, io::Write, path::PathBuf};

fn guess(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    let hints: &[(&str, &[&str])] = &[
        ("mirror", &["зеркал", "раствор", "mirror", "dissolution"]),
        ("relief", &["рельеф", "цмр", "dem", "relief", "топоплан"]),
        ("datum", &["опорн", "datum", "маркир"]),
        ("thickness", &["мощност", "thick", "толщин"]),
        ("collar", &["устья", "collar"]),
        ("interval", &["интервал", "interval", "разбивк"]),
        ("survey", &["замер", "инклином", "survey", "ось скваж"]),
        ("reference", &["справочник", "reference", "легенд"]),
        ("outcrop", &["обнажен", "выход", "outcrop", "наблюден"]),
        ("gauge", &["створ", "gauge"]),
        ("section", &["разрез", "section", "профил"]),
        ("contact", &["кровл", "подошв", "_top", "_bot"]),
    ];
    hints
        .iter()
        .find(|(_, keys)| keys.iter().any(|key| name.contains(key)))
        .map(|(role, _)| *role)
}

pub(crate) fn run(host: &mut dyn Call, p: &J, lang: Lang) -> Result<J, String> {
    let has_previous = p["previous"].as_str().filter(|s| !s.trim().is_empty());
    let mut roles = if let Some(file) = has_previous {
        let bytes = fs::read(file).map_err(|e| e.to_string())?;
        let old: J = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if old["version"] != 1 {
            return Err("Unsupported Isoliner manifest version".into());
        }
        old["roles"]
            .as_object()
            .cloned()
            .ok_or("Invalid manifest roles")?
    } else {
        serde_json::Map::new()
    };
    let current = host.call("host.layers", json!({}))?;
    let layers = current.as_array().ok_or("Missing RustGIS layer list")?;
    let override_layer = p["layer"].as_str().filter(|v| !v.trim().is_empty());
    let override_role = p["role"].as_str().filter(|v| !v.trim().is_empty());
    if override_layer.is_some() != override_role.is_some() {
        return Err("Select both a layer and its role".into());
    }
    let mut overrides = 0;
    let mut rows = Vec::new();
    for layer in layers {
        let id = match &layer["id"] {
            J::String(id) => id.clone(),
            J::Number(id) => id.to_string(),
            _ => continue,
        };
        let name = layer["name"].as_str().unwrap_or(&id);
        let (role, source) = if let Some(role) = override_role
            && override_layer.is_some_and(|v| v == id || v == name)
        {
            overrides += 1;
            (Some(role.to_owned()), "manual")
        } else if let Some(old) = roles.get(&id).and_then(J::as_str) {
            (Some(old.to_owned()), "manifest")
        } else {
            (guess(name).map(str::to_owned), "name")
        };
        if let Some(value) = &role {
            roles.insert(id.to_owned(), json!(value));
        }
        rows.push(json!({"id":id,"name":name,"role":role,"source":if role.is_some(){source}else{"unknown"}}));
    }
    if overrides > 1 {
        return Err("Multiple layers have that name. Use the layer ID.".into());
    }
    if override_layer.is_some() && overrides == 0 {
        return Err("Selected layer was not found".into());
    }
    if rows.is_empty() {
        return Err("Add layers to the project first".into());
    }
    let project = json!({"version":1,"roles":roles});
    let lines = rows
        .iter()
        .map(|row| {
            let role = row["role"].as_str().unwrap_or(match lang {
                Lang::Ru => "роль не определена",
                Lang::En => "role unknown",
            });
            format!("{} — {role}", row["name"].as_str().unwrap_or_default())
        })
        .collect::<Vec<_>>();
    let mut messages = lines;
    let path = if p["write"].as_bool().unwrap_or(true) {
        let file = match p["output"].as_str().filter(|s| !s.trim().is_empty()) {
            Some(path) => {
                let dest = PathBuf::from(path);
                if !dest.is_absolute() {
                    return Err("Use an absolute output path".into());
                }
                dest
            }
            None => run_dir("model-manifest")?.join("model-manifest.json"),
        };
        let bytes = serde_json::to_vec_pretty(&project).map_err(|e| e.to_string())?;
        let mut output = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&file)
            .map_err(|e| e.to_string())?;
        output.write_all(&bytes).map_err(|e| e.to_string())?;
        let path = file.display().to_string();
        messages.push(path.clone());
        Some(path)
    } else {
        None
    };
    Ok(json!({"layers":rows,"path":path,"report":messages.join("\n"),"messages":messages}))
}
