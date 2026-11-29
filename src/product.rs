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

    static GRID: Menu = Menu {
        label: l("Grid and isolines", "Грид и изолинии"),
        icon: Some("catalog"),
        help: Some(l("Grids, kriging and isolines", "Гриды, кригинг и изолинии")),
        layout: None,
        items: &[
            Item::Command("kriging-2d"),
            Item::Command("minimum-curvature"),
            Item::Command("mba-grid"),
            Item::Command("raster-to-isolines"),
            Item::Command("variogram-map"),
            Item::Command("surface-graft"),
        ],
    };

    static TERRAIN: Menu = Menu {
        label: l("Terrain", "Рельеф"),
        icon: Some("relief"),
        help: Some(l("Relief from a DEM", "Рельеф по ЦМР")),
        layout: None,
        items: &[
            Item::Command("topo2raster"),
            Item::Command("fill-depressions"),
            Item::Command("slope-aspect"),
            Item::Command("peaks-pits"),
        ],
    };

    static HYDRO: Menu = Menu {
        label: l("Hydrology", "Гидрология"),
        icon: Some("chart"),
        help: Some(l("Flow, networks and catchments", "Сток, сети и водосборы")),
        layout: None,
        items: &[
            Item::Command("flow-d8"),
            Item::Command("river-network"),
            Item::Command("import-section-table"),
            Item::Command("basins"),
            Item::Command("gauge-report"),
            Item::Command("ditch-catchment"),
            Item::Command("catchment-stats"),
            Item::Command("downhill-trace"),
        ],
    };

    static PREP: Menu = Menu {
        label: l("Diagnostics and cleanup", "Диагностика и правка"),
        icon: Some("table"),
        help: Some(l("Contours, breaklines and DEM cleanup", "Горизонтали, бровки и чистка ЦМР")),
        layout: None,
        items: &[
            Item::Command("bridge-removal"),
            Item::Command("snap-elevations"),
            Item::Command("terrace-smooth"),
            Item::Command("contour-residual"),
            Item::Command("terracing-check"),
            Item::Command("breakline-candidates"),
            Item::Command("breakline-pairs"),
            Item::Command("cut-fill"),
            Item::Command("topo-demo-pit"),
        ],
    };

    static EXTRA: Menu = Menu {
        label: l("Additional analysis", "Дополнительные"),
        icon: Some("chart"),
        help: Some(l("Probability and groundwater flow", "Вероятность и подземный поток")),
        layout: None,
        items: &[Item::Command("probability-threshold"), Item::Command("flow-gradient"), Item::Command("darcy-flux"),
        ],
    };

    static SECTION: Menu = Menu {
        label: l("Sections", "Разрез"),
        icon: Some("table"),
        help: None,
        layout: None,
        items: &[
            Item::Command("section-along-line"),
            Item::Command("section-demo"),
            Item::Command("trace-attitude"),
        ],
    };

    static GEOLOGY: Menu = Menu {
        label: l("5. Geological model", "5. Геологическая модель"),
        icon: Some("table"),
        help: None,
        layout: None,
        items: &[
            Item::Command("stack-check"),
            Item::Command("model-manifest"),
            Item::Command("fold-map"),
        ],
    };

    static SUBS: Menu = Menu {
        label: l("Subsidence", "Оседания"),
        icon: Some("measure"),
        help: Some(l("Tilt, curvature and strain", "Наклоны, кривизна и деформации")),
        layout: None,
        items: &[
            Item::Command("subsidence-tilt-curvature"),
            Item::Command("subsidence-horizontal"),
            Item::Command("subsidence-demo"),
        ],
    };

    static FRACTAL: Menu = Menu {
        label: l("Fractals", "Фракталы"),
        icon: Some("chart"),
        help: Some(l(
            "Fractal dimension of surfaces and masks",
            "Фрактальная размерность поверхностей и масок",
        )),
        layout: None,
        items: &[
            Item::Command("fractal-dimension"),
            Item::Command("box-counting"),
        ],
    };

    static EXCHANGE: Menu = Menu {
        label: l("LandXML exchange", "LandXML"),
        icon: Some("table"),
        help: None,
        layout: None,
        items: &[Item::Command("landxml-read"), Item::Command("landxml-write"), Item::Command("landxml-demo")],
    };

    static QGIS_COMPAT: Menu = Menu {
        label: l("QGIS Processing commands", "QGIS Processing"),
        icon: Some("table"),
        help: Some(l("Commands that use the installed QGIS Isoliner", "Команды, использующие установленный Isoliner для QGIS")),
        layout: None,
        items: &[
            Item::Command("dem-download"),
            Item::Command("topobase-download"),
            Item::Command("topo-demo-relief"),
            Item::Command("categorical-indicator"),
            Item::Command("kriging-external-drift"),
            Item::Command("sgsim"),
            Item::Command("vardensity"),
            Item::Command("ikedkdemo"),
            Item::Command("section-along-line-qgis"),
            Item::Command("drillholes-on-section"),
            Item::Command("composition-on-section"),
            Item::Command("section-intersect-grids"),
            Item::Command("section-intersect-vectors"),
            Item::Command("section-intersect-tin"),
            Item::Command("section-project-objects"),
            Item::Command("section-unproject"),
            Item::Command("shaft-unwrap"),
            Item::Command("section-demo-qgis"),
            Item::Command("stack-demo"),
            Item::Command("stack-build"),
            Item::Command("stack-fix"),
            Item::Command("model-manifest-qgis"),
            Item::Command("rating-curve"),
            Item::Command("flood-extent"),
            Item::Command("demo-river"),
            Item::Command("landxml-read-qgis"),
            Item::Command("landxml-write-qgis"),
        ],
    };

    pub static TAB: Tab = Tab {
        label: l("Isoliner", "Isoliner"),
        groups: &[
            Group {
                label: l("1. Grids and kriging", "1. Гриды и кригинг"),
                layout: Layout::Large,
                items: &[Item::Menu(&GRID)],
            },
            Group {
                label: l("2. Topography", "2. Топография"),
                layout: Layout::Large,
                items: &[Item::Menu(&TERRAIN), Item::Menu(&PREP)],
            },
            Group {
                label: l("3. Additional tools", "3. Дополнительные инструменты"),
                layout: Layout::Large,
                items: &[Item::Menu(&EXTRA)],
            },
            Group {
                label: l("4–5. Sections and geology", "4–5. Разрез и геология"),
                layout: Layout::Large,
                items: &[Item::Menu(&SECTION), Item::Menu(&GEOLOGY)],
            },
            Group {
                label: l("6. Hydrology", "6. Гидрология"),
                layout: Layout::Large,
                items: &[Item::Menu(&HYDRO)],
            },
            Group {
                label: l("7. Fractal analysis", "7. Фрактальный анализ"),
                layout: Layout::Large,
                items: &[Item::Menu(&FRACTAL)],
            },
            Group {
                label: l("8. Exchange and compatibility", "8. Обмен и совместимость"),
                layout: Layout::Large,
                items: &[Item::Menu(&EXCHANGE), Item::Menu(&QGIS_COMPAT), Item::Command("about")],
            },
            Group {
                label: l("9. Subsidence", "9. Оседания"),
                layout: Layout::Large,
                items: &[Item::Menu(&SUBS)],
            },
        ],
    };

    /// Число команд на вкладке (без учёта инструментов панели).
    pub fn command_count() -> usize {
        use std::collections::HashSet;
        let mut ids = HashSet::new();
        let mut walk = |items: &[Item]| {
            for it in items {
                match it {
                    Item::Command(id) if *id != "about" => {
                        ids.insert(*id);
                    }
                    Item::Menu(menu) => {
                        for m in menu.items {
                            if let Item::Command(id) = m
                                && *id != "about"
                            {
                                ids.insert(*id);
                            }
                        }
                    }
                    _ => {}
                }
            }
        };
        for g in TAB.groups {
            walk(g.items);
        }
        ids.len()
    }
}

/// Папка данных расширения во временной папке системы.
pub fn home() -> std::path::PathBuf {
    rustgis_kit::store::temp_home("isoliner")
}

/// Описания инструментов для окна RustGIS. RustGIS 0.8.0 принимает до
/// 64 полей на инструмент, поэтому все поля 1.09 идут в окно.
pub fn catalog() -> Result<Catalog, String> {
    let mut catalog=Catalog::parse(TOOLS_JSON)?;
    tools::file_runs::extend(&mut catalog.tools)?;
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

    fn command(&self, host: &mut dyn Call, req: &J, lang: Lang) -> J {
        match req["id"].as_str().unwrap_or("") {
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
            "about" => {
                let total = tools::OFFERED.iter().filter(|name| tools::file_runs::definition(name).is_none()).count() + tab::command_count();
                let text = format!(
                    "Isoliner {} (module {}), {} tools/commands",
                    env!("CARGO_PKG_VERSION"),
                    self.catalog.version,
                    total
                );
                let _ = host.call("host.notify", json!({"text": &text})).ok();
                json!({"ok": {"text": text}})
            }
            id => no_command(id, lang),
        }
    }
}

/// Группа инструмента по его коду, как в дереве инструментов QGIS.
fn qgis_group(code: &str) -> Option<(&'static str, &'static str)> {
    let mut parts = code.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().unwrap_or(0);
    Some(match (major, minor) {
        (1, _) => ("1. Grids and kriging", "1. Гриды и кригинг"),
        (2, n) if (8..=99).contains(&n) => (
            "2. Topography: diagnostics",
            "2. Топография: диагностика",
        ),
        (2, _) => ("2. Topography", "2. Топография"),
        (3, _) => ("3. Additional tools", "3. Дополнительные инструменты"),
        (4, _) => ("4. Section", "4. Разрез"),
        (5, _) => ("5. Geological model", "5. Геологическая модель"),
        (6, _) => ("6. Hydrology", "6. Гидрология"),
        (7, _) => ("7. Fractal analysis", "7. Фрактальный анализ"),
        (8, _) => ("8. Data exchange", "8. Обмен данными"),
        (9, _) => ("9. Subsidence", "9. Оседания"),
        _ => return None,
    })
}

/// The first level keeps section order. Leaf names still make sense in the
/// flat Tools pane in RustGIS 0.8.0.
fn toolbox_leaf(code: &str) -> (&'static str, &'static str) {
    match code {
        "1.06" | "1.07" | "1.08" | "1.09" => ("Variograms and validation", "Вариограммы и проверка"),
        "1.10" | "1.11" => ("Sampling examples", "Примеры замеров"),
        "1.05" => ("Sampling weights", "Веса замеров"),
        "1.04" => ("Contours from rasters", "Изолинии из растров"),
        "2.04" | "2.05" | "2.06" => ("Relief analysis", "Анализ рельефа"),
        "2.08" | "2.09" | "2.10" | "2.11" | "2.13" | "2.17" => ("DEM diagnostics and repair", "Диагностика и правка ЦМР"),
        "2.12" => ("Earthwork volumes", "Объёмы земляных работ"),
        "2.15" => ("Terrain examples", "Примеры рельефа"),
        "3.08" => ("Density examples", "Примеры для плотности"),
        "3.03" => ("Exceedance probability", "Вероятность превышения"),
        "3.04" | "3.05" => ("Groundwater flow", "Подземный поток"),
        "4.11" | "4.13" => ("Boreholes and bed grades", "Скважины и содержания"),
        "5.06" => ("Surface folding", "Складчатость поверхности"),
        "6.10" => ("Cross-section surveys", "Промеры створов"),
        "6.01" | "6.02" | "6.03" | "6.06" => ("Drainage networks", "Сток и речная сеть"),
        "7.05" => ("Fractal examples", "Примеры фракталов"),
        "7.01" | "7.02" => ("Raster fractal measures", "Фрактальный анализ растров"),
        "7.03" | "7.04" => ("Vector fractal measures", "Фрактальный анализ векторов"),
        "8.01" | "8.03" => ("LandXML files", "Файлы LandXML"),
        "9.03" => ("Subsidence examples", "Примеры сдвижений"),
        "9.01" | "9.02" => ("Deformation measures", "Расчёт деформаций"),
        _ => ("Analysis", "Расчёты"),
    }
}

pub fn apply_toolbox_groups(tools: &mut [J], ru: &mut Map<String, J>) {
    let codes = catalog().map(|cat| {
        cat.tools.into_iter().map(|t| (t.rg_id(), t.code)).collect::<std::collections::HashMap<_,_>>()
    }).unwrap_or_default();
    for tool in tools.iter_mut() {
        if let Some(code) = tool["id"].as_str().and_then(|id| codes.get(id))
            && let Some((section_en, section_ru)) = qgis_group(code)
        {
            let (sub_en, sub_ru) = toolbox_leaf(code);
            let en = format!("{section_en} › {sub_en}");
            let rus = format!("{section_ru} › {sub_ru}");
            tool["toolbox"] = json!(en);
            ru.insert(en, json!(rus));
            ru.insert(section_en.to_owned(), json!(section_ru));
            ru.insert(sub_en.to_owned(), json!(sub_ru));
        }
    }
    tools.sort_by(|a, b| {
        let section = |t: &J| t["toolbox"].as_str().unwrap_or("").to_owned();
        let code = |t: &J| t["id"].as_str().and_then(|id|codes.get(id)).cloned().unwrap_or_default();
        section(a).cmp(&section(b)).then_with(||code(a).cmp(&code(b)))
    });
}

/// `plugin.json` с разделами `tools` и `tab` и переводами их строк.
pub fn manifest(catalog: &Catalog, base: &str) -> Result<String, String> {
    let (mut tools, mut ru) = rustgis_kit::manifest::tools_section(catalog, &OPTIONS);
    apply_toolbox_groups(&mut tools, &mut ru);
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
