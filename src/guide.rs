use crate::about::{open, tr};
use crate::product::{MANIFEST, qgis_group};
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
            if kind == "commands" && !tab.contains(&entry["id"].to_string()) {
                continue;
            }
            let mode = if kind == "tools" {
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
        "<h2>Начало работы</h2><p>На вкладке Isoliner команды работают со слоями открытого проекта. Панель «Инструменты» содержит формы для векторных слоёв, таблиц и файлов. В RustGIS 0.13.0 на пустой карте можно создать таблицу примеров LandXML (8.03) или загрузить первый слой OSM (2.02), если в рамке есть объекты. Файловые формы возвращают таблицу путей. Чтобы открыть результат на карте, выберите «Добавить данные».</p><h2>Примеры</h2><ul><li>От точек к горизонталям. Постройте грид по точкам с числовым полем <a href=\"#tool-1.01\">кригингом 1.01</a>, затем подайте полученный растр в <a href=\"#tool-1.04\">1.04</a> и задайте шаг изолиний в единицах значений растра.</li><li>От ЦМР к водосбору. Подготовьте ЦМР командой <a href=\"#tool-2.04\">2.04</a>, затем используйте <a href=\"#tool-6.01\">6.01</a> для расчёта направления и аккумуляции стока и <a href=\"#tool-6.03\">6.03</a> для выделения бассейнов по ЦМР.</li><li>Профиль рельефа. Откройте ЦМР и линию трассы, затем запустите <a href=\"#tool-4.01\">разрез по линии 4.01</a>. Для учебного набора используйте <a href=\"#tool-4.10\">демо 4.10</a>.</li></ul><h2>Указатель инструментов</h2>",
        "<h2>Getting started</h2><p>Commands on the Isoliner tab work with layers in the current project. The Tools pane provides forms for vector layers, tables and files. In RustGIS 0.13.0, start with an empty map to create the LandXML example table (8.03) or fetch the first OSM layer (2.02) for an extent containing features. File-based forms return a table of paths. Use Add Data to open an output on the map.</p><h2>Examples</h2><ul><li>From points to contours. Grid a numeric field from a point layer with <a href=\"#tool-1.01\">kriging 1.01</a>, then feed the raster into <a href=\"#tool-1.04\">1.04</a> and set the contour interval in raster value units.</li><li>From a DEM to basins. Prepare the DEM with <a href=\"#tool-2.04\">2.04</a>, use <a href=\"#tool-6.01\">6.01</a> to calculate flow direction and accumulation, and use <a href=\"#tool-6.03\">6.03</a> to delineate basins from the DEM.</li><li>Terrain profile. Open a DEM and a route line, then run the <a href=\"#tool-4.01\">section along a line 4.01</a>. For sample data, run <a href=\"#tool-4.10\">demo 4.10</a>.</li></ul><h2>Tool reference</h2>",
    ));
    html.push_str(tr(lang,
        "<p>RustGIS 0.13. Для векторных файлов используйте GeoJSON в системе координат исходных данных.</p>",
        "<p>RustGIS 0.13. Use GeoJSON in the coordinate system of the input data.</p>",
    ));
    html.push_str(tr(lang,
        "<h2>Проверка на примерах</h2><ul><li>3.09 → 3.01, 3.02, 3.06, 3.07. Откройте samples.geojson и drift.tif. Поле класса — class, значение — value, масса — mass. Сравните результат 3.02 с truth.tif.</li><li>5.02 → 5.03 → 5.01. Передайте roof.tif и wells.csv в 5.03. Скопируйте содержимое layers.txt в 5.01 или 5.04.</li><li>6.11 → 6.08 → 6.09. Постройте кривые по sections.csv. Передайте curves.csv и valley.tif в 6.09, расход 30 м³/с. Это предварительная оценка затопления по створам.</li><li>Для 4.07 и 4.08 выбирайте ту же линию, её направление и вертикальное преувеличение. Обратная проекция возвращает точку на ось. Чертёж использует локальные координаты расстояния и высоты.</li></ul>",
        "<h2>Try the examples</h2><ul><li>3.09 → 3.01, 3.02, 3.06, 3.07. Use samples.geojson and drift.tif with class, value or mass. Compare 3.02 with truth.tif.</li><li>5.02 → 5.03 → 5.01. Supply roof.tif and wells.csv to 5.03. Paste the contents of layers.txt into 5.01 or 5.04.</li><li>6.11 → 6.08 → 6.09. Generate curves from sections.csv. Use curves.csv and valley.tif with a discharge of 30 m³/s. This is a preliminary flood estimate.</li><li>For 4.07 and 4.08 use the same axis direction and exaggeration. Inverse projection places points on the axis. Drawings use local chainage and elevation coordinates.</li></ul>",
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
            (&ru, "ru", filename(Lang::En), "RustGIS 0.13"),
            (&en, "en", filename(Lang::Ru), "RustGIS 0.13"),
        ] {
            assert!(guide.contains(&format!("<html lang=\"{language}\">")));
            assert!(guide.contains(&format!("href=\"{other_file}\"")));
            assert!(guide.contains(requirement));
            assert!(guide.matches("<article>").count() >= manifest["tools"].as_array().unwrap().len());
            for anchor in guide.split("href=\"#").skip(1) {
                let id = anchor.split('"').next().unwrap();
                assert_eq!(guide.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
            }
        }
        assert!(ru.contains("Откройте файлы из таблицы результатов"));
        assert!(en.contains("Use Add Data to open the files"));
    }
}
