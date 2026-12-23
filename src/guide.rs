use crate::about::{open, tr};
use crate::product::{MANIFEST, qgis_group};
use crate::qgis_bridge::ALGORITHMS;
use rustgis_kit::Lang;
use serde_json::{Value as J, json};
use std::{collections::BTreeMap, fmt::Write as _, fs};

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn filename(lang: Lang) -> &'static str {
    tr(lang, "isoliner-help-ru.html", "isoliner-help-en.html")
}

fn render(manifest: &J, lang: Lang) -> String {
    let language = tr(lang, "ru", "en");
    let translate = |key: &str| {
        if lang == Lang::Ru {
            manifest["i18n"]["ru"][key]
                .as_str()
                .unwrap_or(key)
                .to_owned()
        } else {
            key.to_owned()
        }
    };
    let get = |entry: &J, key: &str| {
        escape(&translate(entry[key].as_str().unwrap_or("")).replace('\n', " "))
    };
    let tab = manifest["tab"].to_string();
    let mut cards: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (kind, title, help, fields) in [
        ("tools", "name", "summary", "params"),
        ("commands", "label", "help", "form"),
    ] {
        for entry in manifest[kind].as_array().into_iter().flatten() {
            let Some((code, _)) = entry[title]
                .as_str()
                .and_then(|title| title.split_once(' '))
            else {
                continue;
            };
            if qgis_group(code).is_none() {
                continue;
            }
            let id = entry["id"].as_str().unwrap_or("");
            if kind == "commands" && !tab.contains(&entry["id"].to_string()) {
                continue;
            }
            let compatibility = ALGORITHMS.contains(&id) || id.starts_with("processing-");
            let mode = if compatibility {
                "QGIS Processing"
            } else if kind == "tools" {
                tr(lang, "Панель «Инструменты»", "Tools pane")
            } else {
                tr(lang, "Вкладка Isoliner", "Isoliner tab")
            };
            let mut card = format!(
                "<article><h3>{}</h3><p class=\"mode\">{}</p><p>{}</p>",
                get(entry, title),
                mode,
                get(entry, help)
            );
            if compatibility {
                card.push_str(tr(lang,
                    "<p>Требуются QGIS с PyQGIS и Isoliner для QGIS.</p>",
                    "<p>Requires QGIS with PyQGIS and Isoliner for QGIS.</p>",
                ));
                if id.ends_with("-qgis") {
                    let _ = write!(
                        card,
                        "<p>{} <code>plugin:isoliner/{}</code></p>",
                        tr(
                            lang,
                            "Команда для поиска и сценариев",
                            "Command for search and scripts"
                        ),
                        escape(id)
                    );
                }
            }
            if let Some(params) = entry[fields].as_array().filter(|p| !p.is_empty()) {
                let _ = write!(
                    card,
                    "<details><summary>{}</summary><ul>",
                    tr(lang, "Параметры", "Parameters")
                );
                for param in params {
                    let _ = write!(card, "<li><strong>{}</strong>", get(param, "label"));
                    let detail = get(param, "help");
                    if !detail.is_empty() {
                        let _ = write!(card, " — {detail}");
                    }
                    if let Some(default) = param.get("default").filter(|d| !d.is_null()) {
                        let default = match default {
                            J::String(text) if param["kind"] == "choice" => translate(text),
                            J::String(text) => text.clone(),
                            J::Bool(true) => tr(lang, "да", "yes").to_owned(),
                            J::Bool(false) => tr(lang, "нет", "no").to_owned(),
                            value => value.to_string(),
                        };
                        let _ = write!(
                            card,
                            " <span>({} {})</span>",
                            tr(lang, "по умолчанию", "default"),
                            escape(&default)
                        );
                    }
                    card.push_str("</li>");
                }
                card.push_str("</ul></details>");
            }
            card.push_str("</article>");
            cards.entry(code).or_default().push(card);
        }
    }
    let title = tr(
        lang,
        "Справка Isoliner для RustGIS",
        "Isoliner Help for RustGIS",
    );
    let mut html = format!(
        "<!doctype html><html lang=\"{language}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title}</title><style>{}</style></head><body><main><h1>{title}</h1><p>Isoliner {} · <a href=\"{}\" hreflang=\"{}\">{}</a></p>",
        include_str!("guide.css"),
        env!("CARGO_PKG_VERSION"),
        tr(lang, filename(Lang::En), filename(Lang::Ru)),
        tr(lang, "en", "ru"),
        tr(lang, "English", "Русский")
    );
    html.push_str(tr(lang,
        "<h2>Начало работы</h2><p>На вкладке Isoliner команды работают со слоями открытого проекта. Панель «Инструменты» содержит формы для векторных слоёв, таблиц и файлов. В RustGIS 0.10.0 на пустой карте можно создать таблицу примеров LandXML (8.03) или загрузить первый слой OSM (2.02), если в рамке есть объекты. В RustGIS 0.9.0 сначала добавьте слой в проект. Файловые формы возвращают таблицу путей. Чтобы открыть результат на карте, выберите «Добавить данные».</p><h2>Примеры</h2><ul><li>От точек к горизонталям. Постройте грид по точкам с числовым полем <a href=\"#tool-1.01\">кригингом 1.01</a>, затем подайте полученный растр в <a href=\"#tool-1.04\">1.04</a> и задайте шаг изолиний в единицах значений растра.</li><li>От ЦМР к водосбору. Подготовьте ЦМР командой <a href=\"#tool-2.04\">2.04</a>, затем используйте <a href=\"#tool-6.01\">6.01</a> для расчёта направления и аккумуляции стока и <a href=\"#tool-6.03\">6.03</a> для выделения бассейнов по ЦМР.</li><li>Профиль рельефа. Откройте ЦМР и линию трассы, затем запустите <a href=\"#tool-4.01\">разрез по линии 4.01</a>. Для учебного набора используйте <a href=\"#tool-4.10\">демо 4.10</a>.</li></ul><h2>Указатель инструментов</h2>",
        "<h2>Getting started</h2><p>Commands on the Isoliner tab work with layers in the current project. The Tools pane provides forms for vector layers, tables and files. In RustGIS 0.10.0, start with an empty map to create the LandXML example table (8.03) or fetch the first OSM layer (2.02) for an extent containing features. In RustGIS 0.9.0, add a layer first. File-based forms return a table of paths. Use Add Data to open an output on the map.</p><h2>Examples</h2><ul><li>From points to contours. Grid a numeric field from a point layer with <a href=\"#tool-1.01\">kriging 1.01</a>, then feed the raster into <a href=\"#tool-1.04\">1.04</a> and set the contour interval in raster value units.</li><li>From a DEM to basins. Prepare the DEM with <a href=\"#tool-2.04\">2.04</a>, use <a href=\"#tool-6.01\">6.01</a> to calculate flow direction and accumulation, and use <a href=\"#tool-6.03\">6.03</a> to delineate basins from the DEM.</li><li>Terrain profile. Open a DEM and a route line, then run the <a href=\"#tool-4.01\">section along a line 4.01</a>. For sample data, run <a href=\"#tool-4.10\">demo 4.10</a>.</li></ul><h2>Tool reference</h2>",
    ));
    html.push_str(tr(lang,
        "<p>10. Линеаментный анализ. Установите Isoliner 5.13.69 или новее в QGIS. На ленте откройте 10.10. Для примера задайте 450000,460000,6420000,6430000 [EPSG:32640]. Подайте GRID в 10.02, а полученные линии в 10.03 с разрывом 625 м и смещением 50 м. Сравните с OUTPUT. В 10.08 сопоставьте OUTPUT с H2 и H3.</p><p>Для локального анализа обновите также модуль QGIS. В 10.02 выберите долины или хребты и три масштаба. Поле stable_pct показывает долю масштабов с подтверждением линии, включая исходный. Для 10.04, 10.05 и 10.09 попробуйте шаг сетки 500 м и радиус окна 750 м. Задайте файлы дополнительных результатов для локальных роз, осей, градиента и предполагаемых границ. Полигон исключает площадь и линии. Для фильтрации дорог выберите линейный слой или OSM. Запрос OSM передаёт границы участка.</p>",
        "<p>10. Lineament analysis. Install Isoliner 5.13.69 or later in QGIS. From the ribbon run 10.10 with 450000,460000,6420000,6430000 [EPSG:32640]. Use GRID in 10.02, then merge the resulting lines in 10.03 with a 625 m gap and 50 m offset. Check against OUTPUT. In 10.08 compare OUTPUT with H2 and H3.</p><p>Update the QGIS plugin for local analysis. In 10.02 choose valleys or ridges and three scales. The stable_pct field counts the percentage of matching scales including the original. Try a 500 m spacing and 750 m radius in 10.04, 10.05 and 10.09. Choose optional files for local roses, axes, gradient and candidate boundaries. Polygon masks remove both area and lines. Select a line layer or OSM for road filtering. OSM receives the study bounds.</p>",
    ));
    html.push_str("<nav>");
    for section in 1..=10 {
        if let Some((en, ru)) = qgis_group(&section.to_string()) {
            let _ = write!(
                html,
                "<details><summary>{}</summary><p><a href=\"#section-{section}\">{}</a></p><ul>",
                tr(lang, ru, en),
                tr(lang, "К началу раздела", "Go to section")
            );
            let prefix = format!("{section}.");
            for code in cards.keys().filter(|code| code.starts_with(&prefix)) {
                let _ = write!(html, "<li><a href=\"#tool-{code}\">{code}</a></li>");
            }
            html.push_str("</ul></details>");
        }
    }
    html.push_str("</nav>");
    let mut current_section = "";
    let mut ordered: Vec<_> = cards.into_iter().collect();
    ordered.sort_by_key(|(code, _)| (code.len(), *code));
    for (code, variants) in ordered {
        let section = code.split('.').next().unwrap_or("");
        if section != current_section
            && let Some((en, ru)) = qgis_group(code)
        {
            let _ = write!(
                html,
                "<h2 id=\"section-{section}\">{}</h2>",
                tr(lang, ru, en)
            );
            current_section = section;
        }
        let _ = write!(html, "<div class=\"tool\" id=\"tool-{}\">", escape(code));
        for variant in variants {
            html.push_str(&variant);
        }
        html.push_str("</div>");
    }
    html.push_str("</main></body></html>");
    html
}

pub(crate) fn run(lang: Lang, params: &J) -> J {
    let result = (|| {
        let manifest: J = serde_json::from_str(MANIFEST).map_err(|error| error.to_string())?;
        let dir = crate::raster_cmd::run_dir("help-guide")?;
        for language in [Lang::Ru, Lang::En] {
            fs::write(dir.join(filename(language)), render(&manifest, language))
                .map_err(|error| error.to_string())?;
        }
        let path = dir.join(filename(lang));
        if params["open"].as_bool().unwrap_or(true) {
            open(&path)?;
        }
        Ok::<_, String>(path)
    })();
    match result {
        Ok(path) => json!({"ok": {"path": path}}),
        Err(error) => json!({"error": error}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_has_localized_cards_and_valid_navigation() {
        let manifest: J = serde_json::from_str(MANIFEST).unwrap();
        let ru = render(&manifest, Lang::Ru);
        let en = render(&manifest, Lang::En);
        for (guide, language, other_file, requirement) in [
            (&ru, "ru", filename(Lang::En), "Требуются QGIS с PyQGIS"),
            (&en, "en", filename(Lang::Ru), "Requires QGIS with PyQGIS"),
        ] {
            assert!(guide.contains(&format!("<html lang=\"{language}\">")));
            assert!(guide.contains(&format!("href=\"{other_file}\"")));
            assert!(guide.contains(requirement));
            assert_eq!(guide.matches("<article>").count(), 90);
            assert!(guide.matches("id=\"tool-").count() >= 89);
            for anchor in guide.split("href=\"#").skip(1) {
                let id = anchor.split('"').next().unwrap();
                assert_eq!(guide.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
            }
        }
        assert!(ru.contains("Откройте файлы из таблицы результатов"));
        assert!(en.contains("Use Add Data to open the files"));
    }
}
