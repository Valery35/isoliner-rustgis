// Isoliner для RustGIS.
// Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
// SPDX-License-Identifier: Apache-2.0

//! Isoliner как продукт крейта `rustgis-kit`. Протокол RustGIS, окно
//! инструмента, перевод координат и итоги слоями - у крейта. Здесь
//! расчёт инструментов и свои команды.

use rustgis_kit::catalog::Tool;
use rustgis_kit::runner::no_command;
use rustgis_kit::{Call, Catalog, Failure, Lang, Options, Product, Store};
use serde_json::{Map, Value as J, json};

use crate::report::{Report, render};
use crate::tools;

/// Описания инструментов, выгрузка модуля (`tools/export_tools.py`).
pub const TOOLS_JSON: &str = include_str!("../fixtures/tools.json");

/// Основа `plugin.json` без раздела `tools`.
pub const MANIFEST: &str = include_str!("../plugin.json");

/// Internal commands supply native tool forms without registering duplicate search results.
pub(crate) fn command_catalog() -> Result<J, String> {
    let mut manifest: J = serde_json::from_str(MANIFEST).map_err(|e| e.to_string())?;
    let internal: Vec<J> = serde_json::from_str(include_str!("../data/internal_commands.json"))
        .map_err(|e| e.to_string())?;
    manifest["commands"].as_array_mut().ok_or("Missing commands")?.extend(internal);
    Ok(manifest)
}

pub const OPTIONS: Options = Options {
    toolbox: "Isoliner",
    offered: tools::OFFERED,
    xy_tables: &[],
};

/// Своя вкладка ленты Isoliner: растровые команды сгруппированы по
/// разделам модуля QGIS. Инструменты остаются в панели «Инструменты».
pub mod tab {
    use rustgis_kit::manifest::{Group, Item, Label, Layout, Menu, Tab};

    const fn l(en: &'static str, ru: &'static str) -> Label {
        Label { en, ru }
    }

    static HELP: Menu = Menu {
        label: l("Help", "Справка"),
        icon: Some("about"),
        help: None,
        layout: None,
        items: &[Item::Command("help-guide"), Item::Command("about")],
    };

    pub static TAB: Tab = Tab {
        label: l("Isoliner", "Изолайнер"),
        groups: &[Group {
            label: l("Sections", "Разделы"),
            layout: Layout::Large,
            items: &[
                Item::Menu(&Menu {
                    label: l("2. Topography", "2. Топография"),
                    icon: Some("relief"),
                    help: None,
                    layout: None,
                    items: &[
                        Item::Command("dem-glo30"),
                        Item::Panel,
                        Item::Command("snap-elevations"),
                    ],
                }),
                Item::Menu(&Menu {
                    label: l("3. Additional tools", "3. Дополнительные инструменты"),
                    icon: Some("catalog"),
                    help: None,
                    layout: None,
                    items: &[
                        Item::Command("categorical-indicator"),
                        Item::Command("kriging-external-drift"),
                        Item::Command("sgsim"),
                        Item::Command("point-display"),
                    ],
                }),
                Item::Menu(&Menu {
                    label: l("4. Section", "4. Разрез"),
                    icon: Some("chart"),
                    help: None,
                    layout: None,
                    items: &[
                        Item::Command("section-along-line-qgis"),
                        Item::Command("drillholes-on-section"),
                        Item::Command("composition-on-section"),
                        Item::Command("section-intersect-grids"),
                        Item::Command("section-intersect-vectors"),
                        Item::Command("section-intersect-tin"),
                        Item::Command("section-project-objects"),
                        Item::Command("section-unproject"),
                        Item::Command("shaft-unwrap"),
                    ],
                }),
                Item::Menu(&Menu {
                    label: l("5. Geological model", "5. Геологическая модель"),
                    icon: Some("point_layer"),
                    help: None,
                    layout: None,
                    items: &[
                        Item::Command("stack-build"),
                        Item::Command("model-manifest-qgis"),
                    ],
                }),
                Item::Menu(&Menu {
                    label: l("10. Lineament analysis", "10. Линеаментный анализ"),
                    icon: Some("relief"),
                    help: None,
                    layout: None,
                    items: &[
                        Item::Command("processing-lineament-shade"),
                        Item::Command("processing-lineament-extract"),
                        Item::Command("processing-lineament-merge"),
                        Item::Command("processing-lineament-rose"),
                        Item::Command("processing-lineament-density"),
                        Item::Command("processing-lineament-nodes"),
                        Item::Command("processing-lineament-rings"),
                        Item::Command("processing-lineament-compare"),
                        Item::Command("processing-lineament-anomaly"),
                        Item::Command("processing-lineament-demo"),
                    ],
                }),
                Item::Menu(&HELP),
            ],
        }],
    };


}

/// Папка данных расширения во временной папке системы.
pub fn home() -> std::path::PathBuf {
    rustgis_kit::store::temp_home("isoliner")
}

/// Описания инструментов для окна RustGIS. RustGIS 0.8.0 принимает до
/// 64 полей на инструмент, поэтому все поля 1.09 идут в окно.
pub fn catalog() -> Result<Catalog, String> {
    let mut catalog=Catalog::parse(TOOLS_JSON)?;
    let processing: Vec<Tool> = serde_json::from_str(include_str!("../data/processing_forms.json"))
        .map_err(|e| e.to_string())?;
    catalog.tools.extend(processing);
    tools::file_runs::extend(&mut catalog.tools)?;
    let manifest = command_catalog()?;
    catalog.tools.push(crate::topobase::declaration(&manifest)?);
    // Use the reference algorithm title for each visible tool, including native implementations.
    let titles: std::collections::HashMap<_, _> = catalog.tools.iter()
        .filter(|t| t.name.starts_with("processing_"))
        .map(|t| (t.code.clone(), t.title.clone())).collect();
    for tool in &mut catalog.tools {
        let keys = crate::output::vector_keys(&tool.name);
        for param in &mut tool.params {
            if keys.contains(&param.key.as_str()) {
                param.kind = "string".to_owned();
                param.default = Some(json!("TEMPORARY_OUTPUT"));
                param.optional = true;
                param.hint.en = "New GeoPackage or GeoJSON path, or TEMPORARY_OUTPUT.".to_owned();
                param.hint.ru = "Путь нового GeoPackage или GeoJSON, либо TEMPORARY_OUTPUT.".to_owned();
            }
        }
        if tools::PANE.contains(&tool.name.as_str())
            && let Some(title) = titles.get(&tool.code)
        {
            tool.title = title.clone();
            if tool.code == "3.09" {
                tool.title.en = "Example data for indicator and external drift kriging".to_owned();
            }
            tool.title.ru = match tool.code.as_str() {
                "1.01" => "Двумерный кригинг",
                "1.02" => "Интерполяция методом минимальной кривизны",
                "1.03" => "Интерполяция мультисеточными B-сплайнами (MBA)",
                "1.06" => "Экспериментальная вариограмма",
                "2.02" => "Загрузка топоосновы OpenStreetMap",
                "2.09" => "Невязки между горизонталями и ЦМР",
                "2.10" => "Проверка ступенчатости ЦМР",
                "2.14" => "Сопоставление бровок и подошв",
                "3.09" => "Пример данных для индикаторного кригинга и кригинга с дрейфом",
                "5.02" => "Пример пачки пластов",
                "7.02" => "Фрактальная размерность маски методом подсчёта ячеек",
                "8.01" => "Импорт LandXML",
                "8.02" => "Экспорт LandXML",
                "8.03" => "Примеры файлов LandXML",
                _ => title.ru.trim_end_matches(" (демо)"),
            }.to_owned();
        }
    }
    Ok(catalog)
}

pub struct Isoliner {
    pub catalog: Catalog,
}

impl Isoliner {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            catalog: catalog()?,
        })
    }
}

impl Product for Isoliner {
    fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    fn options(&self) -> &Options {
        &OPTIONS
    }

    fn store(&self) -> Store {
        Store::new(home().join("results"))
    }

    fn compute(&self, tool: &Tool, values: &J, lang: Lang) -> Result<(J, Vec<String>), Failure> {
        if let Some(algorithm) = tool.name.strip_prefix("processing_") {
            return crate::qgis_bridge::run_file_form(algorithm, tool, values, lang)
                .map_err(Failure::Run);
        }
        if tool.name == "topobase_osm_tool" {
            return crate::topobase::tool(&tools::Values::new(tool, values, lang)).map_err(Failure::Run);
        }
        if let Some(command)=tools::file_runs::definition(&tool.name) {
            return tools::file_runs::run(self,&command,&tools::Values::new(tool,values,lang),lang).map_err(Failure::Run);
        }
        let mut report = Report::default();
        let result = tools::run(tool, values, lang, &mut report)
            .ok_or_else(|| Failure::Run(tool.name.clone()))?;
        let messages = report.lines.iter().map(|l| l.show(tool, lang)).collect();
        match result {
            Ok(out) => Ok((out, messages)),
            Err(e) => Err(Failure::Run(render(tool, &e.template, &e.args, lang))),
        }
    }

    fn native_frame(&self, tool: &Tool) -> Option<String> {
        (tool.name == "topobase_osm_tool").then(|| "EPSG:4326".to_owned())
    }

    fn command(&self, host: &mut dyn Call, req: &J, lang: Lang) -> J {
        match req["id"].as_str().unwrap_or("") {
            id if id.starts_with("processing-") => {
                match crate::qgis_bridge::run(host, id, &req["params"], lang) {
                    Ok(value) => json!({"ok":value}),
                    Err(error) => json!({"error":error}),
                }
            }
            "point-display" => {
                let p = &req["params"];
                let shape = match p["display"].as_str() {
                    Some("Clusters") => "cluster",
                    Some("Displacement") => "displacement",
                    Some("Original points") => "none",
                    _ => return json!({"error":"Choose a display mode"}),
                };
                if !p["layer"].is_u64() && p["layer"].as_str().is_none_or(|s| s.trim().is_empty()) {
                    return json!({"error":"Choose a point layer"});
                }
                match host.call("layer.aggregation", json!({"layer":p["layer"], "shape":shape})) {
                    Ok(value) => json!({"ok":value}),
                    Err(error) => json!({"error":error}),
                }
            }
            "dem-pick-area" => {
                let Some(bounds) = dem_map_bounds(req) else {
                    return json!({"error": "Select a rectangle on the map."});
                };
                let text = format!("{:.6}, {:.6} → {:.6}, {:.6}", bounds[0], bounds[1], bounds[2], bounds[3]);
                json!({"ok":{"panel":{"items":{"dem-area-summary":{"text":text}}}}})
            }
            "topobase-osm" => match crate::topobase::run(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "dem-glo30" => {
                let mut params = req["params"].clone();
                if params["use_map_area"].as_bool() == Some(true)
                    && let Some(bounds) = dem_map_bounds(req)
                {
                    for (key, value) in ["west", "south", "east", "north"].into_iter().zip(bounds) {
                        params[key] = json!(value);
                    }
                }
                match crate::dem_fetch::download_dem(host, &params) {
                    Ok(mut v) => {
                        if let (Some(name), Some(crs), Some(width), Some(height), Some(path)) =
                            (v["name"].as_str(), v["crs"].as_str(), v["width"].as_u64(),
                                v["height"].as_u64(), v["path"].as_str())
                        {
                            let notes = v["messages"].as_array().into_iter().flatten()
                                .filter_map(J::as_str).collect::<Vec<_>>().join("\n");
                            v["report"] = json!(format!("{name}\n{crs} · {width} × {height}\n{path}\n{notes}"));
                        }
                        json!({"ok": v})
                    },
                    Err(e) => json!({"error": e}),
                }
            }
            "slope-aspect" => match crate::raster_cmd::slope_aspect(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "minimum-curvature" => {
                match crate::raster_cmd::minimum_curvature(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "kriging-2d" => match crate::raster_cmd::kriging_2d(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            }
            "probability-threshold" => {
                match crate::raster_cmd::probability_threshold(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            id @ ("landxml-read" | "landxml-write" | "landxml-demo") => match crate::landxml::run(host,id,&req["params"],lang) { Ok(v)=>json!({"ok":v}), Err(e)=>json!({"error":e}) },
            "darcy-flux" => match crate::raster_cmd::flows::darcy(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "subsidence-demo" => match crate::raster_cmd::flows::trough(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "stack-check" => match crate::raster_cmd::stack::check(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "trace-attitude" => match crate::attitude::run(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "import-section-table" => match crate::survey_sections::run(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            id @ ("section-along-line" | "section-demo" | "model-manifest") if !req["params"]["parameters"].is_null() =>
                match crate::qgis_bridge::run(host, id, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                },
            "section-along-line" => match crate::raster_cmd::profiles::profile(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "section-demo" => match crate::raster_cmd::profiles::demo(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "model-manifest" => match crate::model_manifest::run(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "composition-on-section" if crate::raster_cmd::composition::uses_layers(&req["params"]) => {
                match crate::raster_cmd::composition::run(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            id if crate::qgis_bridge::ALGORITHMS.contains(&id) => {
                match crate::qgis_bridge::run(host, id, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "fold-map" => match crate::raster_cmd::fold_map(host, &req["params"], lang) { Ok(v) => json!({"ok":v}), Err(e) => json!({"error":e}) },
            "flow-gradient" => match crate::raster_cmd::flow_gradient(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            }
            "fill-depressions" => {
                match crate::raster_cmd::fill_depressions(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "flow-d8" => match crate::raster_cmd::flow_d8(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "river-network" => {
                match crate::raster_cmd::river_network(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "peaks-pits" => match crate::raster_cmd::peaks_pits(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "basins" => match crate::raster_cmd::basins(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "terrace-smooth" => {
                match crate::raster_cmd::terrace_smooth(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "contour-residual" => {
                match crate::raster_cmd::contour_residual(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "terracing-check" => {
                match crate::raster_cmd::terracing_check(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "gauge-report" => {
                match crate::raster_cmd::gauge_report(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "ditch-catchment" => {
                match crate::raster_cmd::ditch_catchment(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "catchment-stats" => {
                match crate::raster_cmd::catchment_stats(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "cut-fill" => match crate::raster_cmd::cut_fill_cmd(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "breakline-candidates" => {
                match crate::raster_cmd::breakline_candidates(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "topo-demo-pit" => {
                match crate::raster_cmd::topo_demo_pit(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "snap-elevations" => {
                match crate::raster_cmd::snap_elevations(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "downhill-trace" => {
                match crate::raster_cmd::downhill_trace(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "bridge-removal" => {
                match crate::raster_cmd::bridge_removal(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "breakline-pairs" => {
                match crate::raster_cmd::breakline_pairs(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "topo2raster" => {
                match crate::raster_cmd::topo2raster_cmd(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "mba-grid" => match crate::raster_cmd::mba_grid(host, &req["params"], lang) {
                Ok(v) => json!({"ok": v}),
                Err(e) => json!({"error": e}),
            },
            "raster-to-isolines" => {
                match crate::raster_cmd::raster_to_isolines(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "variogram-map" => {
                match crate::raster_cmd::variogram_map_cmd(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "fractal-dimension" => {
                match crate::raster_cmd::fractal_dimension(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "box-counting" => {
                match crate::raster_cmd::box_counting(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "surface-graft" => {
                match crate::raster_cmd::surface_graft(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "subsidence-tilt-curvature" => {
                match crate::raster_cmd::subsidence_tilt_curvature(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "subsidence-horizontal" => {
                match crate::raster_cmd::subsidence_horizontal(host, &req["params"], lang) {
                    Ok(v) => json!({"ok": v}),
                    Err(e) => json!({"error": e}),
                }
            }
            "help-guide" => crate::guide::run(lang, &req["params"]),
            id @ ("about" | "about-website" | "about-source" | "about-issues" | "about-support"
                | "about-manual" | "about-history" | "about-releases" | "about-journal") => {
                crate::about::run(host, id, lang, &self.catalog.version, tools::PANE.len())
            }
            id => no_command(id, lang),
        }
    }
}

fn dem_map_bounds(req: &J) -> Option<[f64; 4]> {
    let bounds = req["panel"]["values"]["dem-area"]["bbox"].as_array()?;
    let [west, south, east, north] = bounds.as_slice() else { return None };
    Some([west.as_f64()?, south.as_f64()?, east.as_f64()?, north.as_f64()?])
}

/// Группа инструмента по его коду, как в дереве инструментов QGIS.
pub(crate) fn qgis_group(code: &str) -> Option<(&'static str, &'static str)> {
    let major = code.split('.').next()?.parse::<u32>().ok()?;
    Some(match major {
        1 => ("1. Grids and kriging", "1. Гриды и кригинг"),
        2 => ("2. Topography", "2. Топография"),
        3 => ("3. Additional tools", "3. Дополнительные инструменты"),
        4 => ("4. Section", "4. Разрез"),
        5 => ("5. Geological model", "5. Геологическая модель"),
        6 => ("6. Hydrology", "6. Гидрология"),
        7 => ("7. Fractal analysis", "7. Фрактальный анализ"),
        8 => ("8. Data exchange", "8. Обмен данными"),
        9 => ("9. Subsidence", "9. Оседания"),
        10 => ("10. Lineament analysis", "10. Линеаментный анализ"),
        _ => return None,
    })
}

pub fn tool_declarations(catalog: &Catalog) -> Result<(Vec<J>, Map<String, J>), String> {
    let (mut tools, mut ru) = rustgis_kit::manifest::tools_section(catalog, &Options { offered: tools::PANE, ..OPTIONS });
    let codes: std::collections::HashMap<_, _> = catalog
        .tools.iter().map(|tool| (tool.rg_id(), tool.code.as_str())).collect();
    let destinations: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("../data/destinations.json"))
            .map_err(|error| format!("destinations.json: {error}"))?;
    for tool in tools.iter_mut() {
        let id = tool["id"].as_str().unwrap_or_default().to_owned();
        if let Some(fields) = tool["params"].as_array_mut() {
            for field in fields {
                if field["kind"] != "text" { continue; }
                let key = field["name"].as_str().unwrap_or_default();
                let native = id.replace('-', "_");
                let ext = match (id.as_str(), key) {
                    ("landxml-demo-file", "folder") => "folder",
                    ("slope-aspect-file", "out_slope" | "out_aspect") => "tif",
                    ("peaks-pits-file", "output") => "gpkg",
                    _ if crate::output::vector_keys(&native).iter()
                        .any(|k| k.eq_ignore_ascii_case(key)) => "gpkg",
                    _ => match destinations.get(&format!("{id}/{key}")) {
                        Some(v) => v.as_str(),
                        None => continue,
                    },
                };
                // RustGIS 0.11 omits empty paths. The original catalogue still
                // supplies TEMPORARY_OUTPUT or the optional empty default.
                let auto = field["default"] == "TEMPORARY_OUTPUT";
                let (en, translated) = if ext == "folder" && id != "landxml-demo-file" {
                    ("Choose a parent folder for a new subfolder. Leave blank for temporary results.",
                     "Выберите папку для нового подкаталога. Пустое поле оставляет результаты во временной папке.")
                } else if auto {
                    ("Choose a new destination or leave blank for temporary results.",
                     "Выберите новое место сохранения или оставьте поле пустым для временного результата.")
                } else {
                    ("Choose a new file. Leave blank to skip this output.",
                     "Выберите новый файл. Пустое поле отключает этот результат.")
                };
                let file_name = format!("{id}-{key}.{ext}");
                let Some(obj) = field.as_object_mut() else { continue };
                obj.remove("default");
                obj.remove("required");
                if ext == "folder" {
                    field["kind"] = json!("folder");
                } else {
                    field["kind"] = json!("file");
                    field["mode"] = json!("save");
                    field["default"] = json!(file_name);
                    field["extensions"] = match ext {
                        "gpkg" if !id.starts_with("processing-") => json!(["gpkg", "geojson"]),
                        "tif" => json!(["tif", "tiff"]),
                        _ => json!([ext]),
                    };
                }
                field["help"] = json!(en);
                ru.insert(en.into(), json!(translated));
            }
        }
        if let Some(code) = tool["id"].as_str().and_then(|id| codes.get(id))
            && let Some((section_en, section_ru)) = qgis_group(code)
        {
            tool["toolbox"] = json!(format!("Изолайнер › {section_en}"));
            ru.insert(section_en.to_owned(), json!(section_ru));
        }
        if tool["id"].as_str().is_some_and(|id| id.ends_with("-file"))
            && let Some(summary) = tool["summary"].as_str()
        {
            let summary_ru = ru.get(summary).and_then(J::as_str).unwrap_or(summary);
            let en = format!("{summary}\nUse Add Data to open the files listed in the result table.");
            let translated = format!(
                "{summary_ru}\nОткройте файлы из таблицы результатов через «Добавить данные»."
            );
            ru.insert(en.clone(), json!(translated));
            tool["summary"] = json!(en);
        }
    }
    tools.sort_by(|a, b| {
        let section = |t: &J| t["toolbox"].as_str().unwrap_or("").to_owned();
        let code = |t: &J| t["id"].as_str().and_then(|id| codes.get(id)).copied().unwrap_or("");
        section(a).cmp(&section(b)).then_with(|| code(a).cmp(code(b)))
    });
    Ok((tools, ru))
}

/// `plugin.json` с разделами `tools` и `tab` и переводами их строк.
pub fn manifest(catalog: &Catalog, base: &str) -> Result<String, String> {
    let (tools, mut ru) = tool_declarations(catalog)?;
    let base_val: J = serde_json::from_str(base).map_err(|e| e.to_string())?;
    let empty = Vec::new();
    let commands: Vec<&str> = base_val["commands"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .map(|c| c["id"].as_str().unwrap_or(""))
        .collect();
    let (tab, tab_ru) =
        rustgis_kit::manifest::tab_section(&tab::TAB, catalog, &OPTIONS, &commands)
            .map_err(|e| e.to_string())?;
    ru.extend(tab_ru);
    rustgis_kit::manifest::splice_all(base, &tools, Some(&tab), &ru)
}
