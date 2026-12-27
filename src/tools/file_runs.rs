use crate::{geotiff, product::Isoliner, raster_cmd::run_dir, tools::Values};
use rustgis_kit::{Call, Lang, Product, catalog::Tool};
use serde_json::{Value as J, json};
use std::{fs, path::PathBuf};

/// Commands that can run on selected files without reading the active project.
pub const COMMANDS: &[&str] = &[
    "terrain-example",
    "beds-example",
    "beds-build",
    "beds-correct",
    "river-example",
    "river-rating",
    "river-flood",
    "circle-votes",
    "lineament-anomaly",
    "profile-grade",
    "drawing-wells",
    "drawing-grids",
    "drawing-cross",
    "drawing-tin",
    "drawing-project",
    "drawing-inverse",
    "drawing-shaft",
    "geo-example",
    "geo-indicator",
    "geo-drift",
    "geo-sgs",
    "geo-support",
    "minimum-curvature",
    "kriging-2d",
    "stack-check",
    "trace-attitude",
    "section-along-line",
    "lineament-merge",
    "contour-residual",
    "gauge-report",
    "ditch-catchment",
    "downhill-trace",
    "breakline-pairs",
    "topo2raster",
    "mba-grid",
    "variogram-map",
    "landxml-write",
    "surface-graft",
    "snap-elevations",
    "lineament-shade",
    "lineament-extract",
    "lineament-rose",
    "lineament-density",
    "lineament-nodes",
    "lineament-compare",
    "lineament-demo",
    "slope-aspect",
    "probability-threshold",
    "fold-map",
    "landxml-read",
    "landxml-demo",
    "darcy-flux",
    "subsidence-demo",
    "section-demo",
    "import-section-table",
    "flow-gradient",
    "subsidence-tilt-curvature",
    "subsidence-horizontal",
    "fill-depressions",
    "flow-d8",
    "river-network",
    "peaks-pits",
    "basins",
    "catchment-stats",
    "cut-fill",
    "breakline-candidates",
    "topo-demo-pit",
    "bridge-removal",
    "terrace-smooth",
    "terracing-check",
    "raster-to-isolines",
    "fractal-dimension",
    "box-counting",
];

pub fn definition(name: &str) -> Option<String> {
    let command = name.strip_suffix("_file")?.replace('_', "-");
    COMMANDS.contains(&command.as_str()).then_some(command)
}

pub fn extend(tools: &mut Vec<Tool>) -> Result<(), String> {
    let manifest = crate::product::command_catalog()?;
    let translated = |s: &str| manifest["i18n"]["ru"][s].as_str().unwrap_or(s).to_owned();
    for id in COMMANDS {
        let cmd = manifest["commands"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| c["id"] == *id)
            .ok_or_else(|| format!("Missing command {id}"))?;
        let label = cmd["label"].as_str().ok_or("Missing command label")?;
        let (code, en) = label.split_once(' ').ok_or("Missing tool number")?;
        let ru_label = translated(label);
        let ru = ru_label
            .strip_prefix(code)
            .unwrap_or(&ru_label)
            .trim()
            .replace('\n', " ");
        let help = cmd["help"].as_str().unwrap_or("");
        let mut params = Vec::new();
        for p in cmd["form"].as_array().into_iter().flatten() {
            let name = p["name"].as_str().ok_or("Missing parameter name")?;
            let label = p["label"].as_str().ok_or("Missing parameter label")?;
            let mut required = p["required"] == true;
            let mut extensions = Vec::new();
            let kind = match p["kind"].as_str() {
                Some("csv") => {
                    extensions = vec!["csv"];
                    "file"
                }
                Some("rasterLayer") => {
                    extensions = vec!["tif", "tiff"];
                    "file"
                }
                Some("pointLayer" | "vectorLayer") if *id == "import-section-table" => continue,
                Some("text") if name == "file" => {
                    extensions = if *id == "landxml-read" {
                        vec!["xml", "landxml"]
                    } else {
                        vec!["csv"]
                    };
                    required = true;
                    "file"
                }
                Some("vectorLayer" | "pointLayer" | "polygonLayer") => {
                    extensions = vec!["geojson", "json"];
                    "file"
                }
                Some("field" | "numericField" | "text") => "string",
                Some("choice") => "enum",
                Some("number") if p["integer"] == true => "integer",
                Some("number") => "number",
                Some("bool") => "bool",
                _ => return Err(format!("Unsupported file tool parameter {id}/{name}")),
            };
            let label_en = if p["kind"] == "rasterLayer" {
                format!("{label} (GeoTIFF)")
            } else {
                label.into()
            };
            let label_ru = if p["kind"] == "rasterLayer" {
                format!("{} (GeoTIFF)", translated(label))
            } else {
                translated(label)
            };
            let options = p["choices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(J::as_str)
                .map(|v| json!({"en":v,"ru":translated(v)}))
                .collect::<Vec<_>>();
            let default = if kind == "enum" {
                options
                    .iter()
                    .position(|v| v["en"] == p["default"])
                    .map_or(J::Null, |i| json!(i))
            } else {
                p["default"].clone()
            };
            let (hint_en, hint_ru) = match (kind, p["help"].as_str()) {
                (_, Some(help)) if !help.is_empty() => (help.to_owned(), translated(help)),
                ("file", _) => (
                    format!("Select an existing {} file.", extensions.join(" / ")),
                    format!("Выберите существующий файл {}.", extensions.join(" / ")),
                ),
                _ => (String::new(), String::new()),
            };
            params.push(json!({"key":name,"kind":kind,"optional":!required,"label":{"en":label_en,"ru":label_ru},
                "hint":{"en":hint_en,"ru":hint_ru},"default":default,"extensions":extensions,"options":options}));
        }
        let help_en = format!(
            "{help}\nOutputs are listed in the result table and can be opened with Add Data."
        );
        let help_ru = format!(
            "{}\nПути выходных файлов будут в таблице результатов. Их можно открыть через «Добавить данные».",
            translated(help)
        );
        let tool: Tool = serde_json::from_value(json!({
            "name":format!("{}_file",id.replace('-',"_")),"code":code,
            "title":{"en":format!("{}",en.replace('\n'," ")),"ru":format!("{ru}")},
            "help":{"en":help_en,"ru":help_ru},"params":params
        }))
        .map_err(|e| e.to_string())?;
        tools.push(tool);
    }
    Ok(())
}

#[derive(Default)]
struct FileResults {
    first_raster: Option<PathBuf>,
    files: Vec<PathBuf>,
    vectors: Vec<J>,
}

impl Call for FileResults {
    fn call(&mut self, op: &str, p: J) -> Result<J, String> {
        match op {
            "share.exportRaster" => {
                let source = PathBuf::from(p["layer"].as_str().ok_or("Select a GeoTIFF file")?);
                let staged = PathBuf::from(p["path"].as_str().ok_or("Missing staging path")?);
                if !source.is_file() {
                    return Err("Select an existing GeoTIFF file".into());
                }
                fs::copy(&source, &staged).map_err(|e| e.to_string())?;
                if self.first_raster.is_none() {
                    self.first_raster = Some(staged.clone());
                }
                Ok(json!({"path":staged}))
            }
            "host.features" => {
                let path = p["layer"].as_str().ok_or("Select a GeoJSON file")?;
                let data: J = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                if data["type"] != "FeatureCollection" || !data["features"].is_array() {
                    return Err("Expected GeoJSON FeatureCollection".into());
                }
                if let Some(target) = p["crs"].as_str().filter(|s| s.starts_with("EPSG:"))
                    && let Some(source) = data["crs"]["properties"]["name"].as_str()
                    && source.rsplit(':').next() != target.rsplit(':').next()
                {
                    return Err(format!("Reproject {path} to {target} first"));
                }
                Ok(data)
            }
            "layer.addData" => {
                let path = PathBuf::from(p["path"].as_str().ok_or("Missing output path")?);
                if !path.is_file() {
                    return Err("Output file is missing".into());
                }
                self.files.push(path);
                Ok(json!({}))
            }
            "host.addLayer" => {
                self.vectors.push(p);
                Ok(json!({}))
            }
            _ => Err(format!("This file tool cannot call {op}")),
        }
    }
}

pub fn run(
    product: &Isoliner,
    command: &str,
    v: &Values<'_>,
    lang: Lang,
) -> Result<(J, Vec<String>), String> {
    let mut params = serde_json::Map::new();
    for param in &v.tool.params {
        let mut value = v.get(&param.key);
        if param.kind == "enum"
            && let Some(i) = value.as_u64()
        {
            value = param
                .options
                .get(i as usize)
                .map_or(J::Null, |o| json!(o.en));
        }
        if !value.is_null() {
            params.insert(param.key.clone(), value);
        }
    }
    let mut disk = FileResults::default();
    let reply = if command.starts_with("geo-")
        || command.starts_with("drawing-")
        || command == "profile-grade"
        || command.starts_with("beds-")
        || matches!(command, "terrain-example" | "circle-votes")
        || matches!(command, "river-flood" | "river-rating" | "river-example")
    {
        json!({"ok":crate::native::run(command,&J::Object(params))?})
    } else if command.starts_with("lineament-") {
        json!({"ok":crate::lineaments::run(command,&J::Object(params))?})
    } else {
        product.command(&mut disk, &json!({"id":command,"params":params}), lang)
    };
    if let Some(error) = reply["error"].as_str() {
        return Err(error.to_owned());
    }
    let messages = reply["ok"]["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(J::as_str)
        .filter(|_| command != "section-demo")
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if !disk.vectors.is_empty() {
        let dir = run_dir(command)?;
        let raster_crs = disk
            .first_raster
            .as_ref()
            .and_then(|p| geotiff::read(p).ok())
            .and_then(|grid| grid.epsg());
        for (i, mut data) in disk.vectors.into_iter().enumerate() {
            if data["geojson"]["crs"].is_null()
                && let Some(code) = raster_crs
            {
                data["geojson"]["crs"] =
                    json!({"type":"name","properties":{"name":format!("EPSG:{code}")}});
            }
            let path = dir.join(format!("result-{}.geojson", i + 1));
            fs::write(
                &path,
                serde_json::to_vec(&data["geojson"]).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            disk.files.push(path);
        }
    }
    for message in &messages {
        let path = PathBuf::from(message);
        if path.is_absolute() && path.is_file() && !disk.files.contains(&path) {
            disk.files.push(path);
        }
    }
    let output = if disk.files.is_empty() {
        json!({})
    } else {
        let name = format!("{} {}", v.tool.code, v.tool.title.get(lang));
        let features = disk
            .files
            .iter()
            .map(|p| json!({"values":{"file":p.file_name().map(|v|v.to_string_lossy()),"path":p}}))
            .collect::<Vec<_>>();
        json!({"FILES":{"name":name,"geometry":"none","features":features}})
    };
    let mut log = messages;
    for path in &disk.files {
        let text = path.display().to_string();
        if !log.contains(&text) {
            log.push(text);
        }
    }
    Ok((output, log))
}
