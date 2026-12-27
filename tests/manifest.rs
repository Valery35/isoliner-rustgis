// Isoliner для RustGIS.
// Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
// SPDX-License-Identifier: Apache-2.0

//! Согласие `plugin.json` с `fixtures/tools.json` и правила RustGIS.
//! `ISOLINER_MANIFEST=1 cargo test` переписывает разделы `tools`, `tab` и их
//! строки в `plugin.json`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use isoliner_rustgis::product::OPTIONS;
use serde_json::{Value as J, json};

fn path() -> String {
    format!("{}/plugin.json", env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn manifest_tools_follow_tools_json() {
    let kit = isoliner_rustgis::product::catalog().unwrap();
    let (tools, mut ru) = isoliner_rustgis::product::tool_declarations(&kit).unwrap();
    // вкладка ленты собирается крейтом из product::tab::TAB
    let base: J = serde_json::from_slice(&std::fs::read(path()).unwrap()).unwrap();
    let commands: Vec<&str> = base["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    let (tab, tab_ru) = rustgis_kit::manifest::tab_section(
        &isoliner_rustgis::product::tab::TAB,
        &kit,
        &OPTIONS,
        &commands,
    )
    .unwrap();
    ru.extend(tab_ru);
    if std::env::var_os("ISOLINER_MANIFEST").is_some() {
        let text = std::fs::read_to_string(path()).unwrap();
        let text = rustgis_kit::manifest::splice_all(&text, &tools, Some(&tab), &ru).unwrap();
        std::fs::write(path(), text).unwrap();
    }
    let m: J = serde_json::from_slice(&std::fs::read(path()).unwrap()).unwrap();
    assert_eq!(
        m["tools"],
        json!(tools),
        "plugin.json устарел: ISOLINER_MANIFEST=1 cargo test"
    );
    assert_eq!(
        m["tab"], tab,
        "вкладка устарела: ISOLINER_MANIFEST=1 cargo test"
    );
    for (k, v) in &ru {
        assert_eq!(&m["i18n"]["ru"][k], v, "нет перевода: {k}");
    }
    // каждый предложенный инструмент есть в описаниях и в манифесте
    assert_eq!(tools.len(), isoliner_rustgis::tools::PANE.len());
    for name in OPTIONS.offered {
        assert!(kit.tool(name).is_some(), "{name} нет в tools.json");
    }
    // правила RustGIS: имена, число полей, пункты списков
    for t in &tools {
        let id = t["id"].as_str().unwrap();
        assert!(
            id.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        );
        let ps = t["params"].as_array().unwrap();
        // полей может не быть (4.11), больше 64 RustGIS 0.8.0 не примет
        assert!(ps.len() <= 64);
        for p in ps {
            let n = p["name"].as_str().unwrap();
            assert!(n.starts_with(|c: char| c.is_ascii_lowercase()), "{n}");
            assert!(
                n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "{n}"
            );
            if p["kind"] == "choice" {
                let ch = p["choices"].as_array().unwrap();
                assert!((1..=64).contains(&ch.len()));
                assert!(ch.contains(&p["default"]));
            }
        }
    }
    let mut group_by_number = std::collections::BTreeMap::new();
    for entry in &tools {
        let t = kit.by_rg_id(entry["id"].as_str().unwrap()).unwrap();
        let section = t.code.split('.').next().unwrap();
        let toolbox = entry["toolbox"].as_str().unwrap();
        let group = toolbox.strip_prefix("Изолайнер › ").unwrap();
        assert!(group.starts_with(&format!("{section}. ")));
        assert!(!group.contains('›'));
        if let Some(previous) = group_by_number.insert(section, toolbox) {
            assert_eq!(previous, toolbox, "повтор раздела {section}");
        }
        let summary = entry["summary"].as_str().unwrap();
        assert!(!summary.is_empty(), "нет справки {}", t.code);
        assert!(
            m["i18n"]["ru"][summary].is_string(),
            "нет перевода справки {}",
            t.code
        );
        if t.rg_id().ends_with("-file") {
            assert!(summary.contains("result table"));
        }
    }
    assert_eq!(group_by_number.len(), 9);
    assert!(tools.len() <= 64, "RustGIS 0.12 MAX_TOOLS");
    let section = m["commands"].as_array().unwrap().iter()
        .filter(|c| c["id"].as_str().unwrap().starts_with("processing-lineament-"))
        .collect::<Vec<_>>();
    assert_eq!(section.len(), 10);
    for cmd in section {
        assert!(m["tab"].to_string().contains(&cmd["id"].to_string()));
        assert!(m["i18n"]["ru"][cmd["label"].as_str().unwrap()].is_string());
        for field in cmd["form"].as_array().unwrap() {
            if field["kind"] == "file" {
                assert_eq!(field["mode"], "save");
            }
        }
    }
    check_tab(&m);
    let mut visible = std::collections::BTreeSet::new();
    for tool in &tools {
        let title = tool["name"].as_str().unwrap();
        assert!(visible.insert(title.split_whitespace().next().unwrap()), "duplicate: {title}");
        assert!(!title.contains("(files)") && !title.contains("full QGIS form"));
    }
    for command in m["commands"].as_array().unwrap() {
        let label = command["label"].as_str().unwrap();
        if label.starts_with(|c: char| c.is_ascii_digit()) {
            assert!(visible.insert(label.split_whitespace().next().unwrap()), "duplicate: {label}");
        }
    }
    assert_eq!(visible.len(), 90);
    for code in visible {
        let hits = tools.iter().chain(m["commands"].as_array().unwrap()).filter(|entry| {
            let title = entry["name"].as_str().or(entry["label"].as_str()).unwrap();
            title.contains(code) || m["i18n"]["ru"][title].as_str().unwrap_or("").contains(code)
                || entry["id"].as_str().unwrap().contains(code)
        }).count();
        assert_eq!(hits, 1, "Search matches multiple labels for {code}");
    }
    let codes: std::collections::BTreeSet<_> = m["commands"]
        .as_array()
        .unwrap()
        .iter()
        .chain(m["tools"].as_array().unwrap())
        .filter_map(|entry| entry["label"].as_str().or_else(|| entry["name"].as_str()))
        .filter_map(|label| label.split_whitespace().next())
        .collect();
    let qgis: J = serde_json::from_str(include_str!("../tools/qgis_algs.json")).unwrap();
    for algorithm in qgis.as_array().unwrap() {
        let label = algorithm["name"].as_str().unwrap();
        let code = label.split_whitespace().next().unwrap();
        assert!(codes.contains(code), "нет точки входа для {label}");
    }
    assert!(
        m["panel"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["command"] == "help-guide")
    );
    // версия манифеста - версия крейта
    assert_eq!(m["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(m["id"], "isoliner");
}

/// Значки, которые RustGIS 0.6.0 знает (`crates/ui-egui/src/icons.rs`);
/// неизвестное имя рисуется куском пазла.
const ICONS: &[&str] = &[
    "catalog",
    "about",
    "chart",
    "point_layer",
    "relief",
    "table",
    "measure",
];

/// Записи меню и группы: (группа, запись), меню разворачиваются.
fn entries<'a>(group: &str, items: &'a [J], out: &mut Vec<(String, &'a J)>, depth: usize) {
    assert!(depth <= 4, "меню глубже четырёх уровней");
    for it in items {
        if let Some(menu) = it["menu"].as_str() {
            let sub = it["items"].as_array().unwrap();
            assert!((1..=32).contains(&sub.len()), "меню {menu}: 1-32 записи");
            out.push((group.to_string(), it));
            entries(group, sub, out, depth + 1);
        } else {
            out.push((group.to_string(), it));
        }
    }
}

/// Вкладка ленты: команды в своих группах, переводы есть, значки известные,
/// пределы RustGIS соблюдены.
fn check_tab(m: &J) {
    let tab = &m["tab"];
    let ru = &m["i18n"]["ru"];
    let label = tab["label"].as_str().unwrap();
    assert!(!["Home", "Data", "Style", "Analyze", "Plugins"].contains(&label));
    let groups = tab["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    let menus = groups[0]["items"].as_array().unwrap();
    let labels: Vec<_> = menus.iter().map(|m| m["menu"].as_str().unwrap()).collect();
    assert_eq!(labels, ["2. Topography", "3. Additional tools", "4. Section", "5. Geological model", "10. Lineament analysis", "Help"]);
    let commands: Vec<&str> = m["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    let mut all = Vec::new();
    for g in groups {
        let gl = g["label"].as_str().unwrap();
        assert!(gl.chars().count() <= 32);
        assert!(ru[gl].is_string(), "нет перевода группы {gl}");
        let items = g["items"].as_array().unwrap();
        let max = if g["layout"].as_str() == Some("small") {
            48
        } else {
            16
        };
        assert!(
            (1..=max).contains(&items.len()),
            "group {gl}: {} items",
            items.len()
        );
        entries(gl, items, &mut all, 1);
    }
    let mut seen = std::collections::HashSet::new();
    for (_, it) in &all {
        if let Some(menu) = it["menu"].as_str() {
            assert!(ru[menu].is_string(), "нет перевода меню {menu}");
            if let Some(h) = it["help"].as_str() {
                assert!(ru[h].is_string(), "нет перевода подсказки {h}");
            }
            let icon = it["icon"].as_str().unwrap_or("");
            assert!(ICONS.contains(&icon), "значок {icon} неизвестен RustGIS");
            continue;
        }
        let id = it.as_str().unwrap();
        assert!(seen.insert(id), "повтор на вкладке: {id}");
        if id == "panel" {
            assert!(
                m["panel"]["title"].is_string(),
                "панель объявлена на вкладке"
            );
        } else {
            assert!(commands.contains(&id), "нет команды {id}");
        }
    }
    for c in m["commands"].as_array().unwrap() {
        let icon = c["icon"].as_str().unwrap_or("");
        assert!(
            ICONS.contains(&icon),
            "значок команды {icon} неизвестен RustGIS"
        );
    }
    for (ribbon_id, tool_id) in [
        ("topobase-osm", "topobase-osm-tool"),
        ("topobase-download", "topobase-osm-tool"),
        ("landxml-demo", "landxml-demo-file"),
    ] {
        assert!(!seen.contains(ribbon_id));
        assert!(!commands.contains(&ribbon_id));
        assert!(
            m["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["id"] == tool_id)
        );
    }
}

#[test]
fn public_processing_forms_cover_every_qgis_parameter() {
    let source: Vec<rustgis_kit::catalog::Tool> =
        serde_json::from_str(include_str!("../data/processing_forms.json")).unwrap();
    let m: J = serde_json::from_slice(&std::fs::read(path()).unwrap()).unwrap();
    for algorithm in source {
        let code = format!("{} ", algorithm.code);
        let mut entries = m["tools"].as_array().unwrap().iter()
            .map(|entry| (&entry["name"], &entry["params"]))
            .chain(m["commands"].as_array().unwrap().iter()
                .map(|entry| (&entry["label"], &entry["form"])))
            .filter(|(title, _)| title.as_str().is_some_and(|label| label.starts_with(&code)));
        let (_, fields) = entries.next().unwrap();
        assert!(entries.next().is_none(), "Duplicate search result for {code}");
        let names: Vec<_> = fields.as_array().unwrap().iter()
            .filter_map(|field| field["name"].as_str())
            .map(|name| name.strip_prefix("q_").unwrap_or(name)).collect();
        for param in &algorithm.params {
            let key = param.key.as_str();
            let equivalent: &[&str] = match (algorithm.code.as_str(), key) {
                ("2.01" | "2.02", "EXTENT") => &["west", "south", "east", "north"],
                ("2.01", "TARGET_CRS") => &["target_epsg"],
                ("2.01", "GEM15_BAND") => &["gem_band"],
                ("2.02", k) if k.starts_with("GET_") => &[&k[4..]],
                _ => &[key],
            };
            for expected in equivalent {
                assert!(names.iter().any(|name| name.eq_ignore_ascii_case(expected)),
                    "Missing {code}{key} ({expected})");
            }
        }
    }
}

#[test]
fn desktop_destinations_are_optional_paths() {
    let manifest: J = serde_json::from_slice(&std::fs::read(path()).unwrap()).unwrap();
    let outputs: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("../data/destinations.json")).unwrap();
    let mut used = 0;
    for tool in manifest["tools"].as_array().unwrap() {
        let id = tool["id"].as_str().unwrap();
        for field in tool["params"].as_array().unwrap() {
            let name = field["name"].as_str().unwrap();
            let key = format!("{id}/{name}");
            let ext = outputs.get(&key);
            if ext.is_some() {
                used += 1;
                assert!(field["mode"] == "save" || field["kind"] == "folder", "{key}");
            }
            if field["mode"] == "save" {
                assert_eq!(field["kind"], "file");
                assert_ne!(field["required"], true);
                assert_ne!(field["default"], "TEMPORARY_OUTPUT");
                if let Some(ext) = ext {
                    assert!(field["extensions"].as_array().unwrap().contains(&json!(ext)));
                }
            }
            if field["kind"] == "folder" {
                assert!(field.get("default").is_none());
            }
        }
    }
    assert!(used > 100);
}

#[test]
fn merge_additional_network_uses_supported_layer_selector() {
    let m: J = serde_json::from_slice(&std::fs::read(path()).unwrap()).unwrap();
    let merge = m["commands"].as_array().unwrap().iter()
        .find(|cmd| cmd["id"] == "processing-lineament-merge").unwrap();
    let input = merge["form"].as_array().unwrap().iter()
        .find(|field| field["name"] == "q_additional").unwrap();
    assert_eq!(input["kind"], "vectorLayer");
}
