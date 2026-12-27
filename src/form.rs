use serde_json::{Value as J, json};
use std::path::Path;
pub(crate) fn form_parameters(id: &str, values: &J) -> Result<J, String> {
    let manifest = crate::product::command_catalog()?;
    let fields = manifest["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|command| command["id"] == id)
        .and_then(|command| command["form"].as_array())
        .ok_or("Command form is missing.")?;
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
    if id == "processing-lineament-compare" {
        let mut others = Vec::new();
        if let Some(J::String(paths)) = params.remove("OTHERS") {
            for path in paths
                .split([';', '\n'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if !Path::new(path).is_absolute() || !Path::new(path).is_file() {
                    return Err(format!("OTHERS: {path}"));
                }
                others.push(json!(path));
            }
        }
        for key in ["extra_network", "extra_network2"] {
            if let Some(layer) = values[key].as_str().filter(|s| !s.trim().is_empty()) {
                if values["q_input"] == layer
                    && values["file_input"].as_str().unwrap_or("").is_empty()
                {
                    return Err(
                        "Select a different comparison layer / Выберите другой горизонт".into(),
                    );
                }
                let item = json!({"layer":layer, "raster":false});
                if !others.contains(&item) {
                    others.push(item);
                }
            }
        }
        if others.is_empty() {
            return Err("Select a comparison network / Выберите сеть другого горизонта".into());
        }
        params.insert("OTHERS".into(), J::Array(others));
    }
    Ok(J::Object(params))
}
