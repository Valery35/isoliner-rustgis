use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};
use std::ffi::OsStr;
use std::process::Command;

const SITE: &str = "https://www.informpp.ru/";
const SOURCE: &str = "https://github.com/Valery35/isoliner-rustgis";
const ISSUES: &str = "https://github.com/Valery35/isoliner-rustgis/issues";
const RELEASES: &str = "https://github.com/Valery35/isoliner-rustgis/releases";
const SUPPORT: &str = concat!(
    "https://github.com/Valery35#",
    "%D0%BF%D0%BE%D0%B4%D0%B4%D0%B5%D1%80%D0%B6%D0%B0%D1%82%D1%8C-",
    "%D1%80%D0%B0%D0%B7%D1%80%D0%B0%D0%B1%D0%BE%D1%82%D0%BA%D1%83"
);
const MANUAL_RU: &str =
    "https://github.com/Valery35/qgis-isoliner/blob/main/grid_isolines/doc/Isoliner.pdf";
const MANUAL_EN: &str =
    "https://github.com/Valery35/qgis-isoliner/blob/main/grid_isolines/doc/Isoliner_en.pdf";

pub(crate) fn open(target: impl AsRef<OsStr>) -> Result<(), String> {
    let executable = if cfg!(target_os = "windows") {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(executable)
        .arg(target.as_ref())
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("{}\n{error}", target.as_ref().to_string_lossy()))
}

pub(crate) fn tr(lang: Lang, ru: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

pub(crate) fn run(
    host: &mut dyn Call,
    command: &str,
    lang: Lang,
    reference_version: &str,
    tools: usize,
) -> J {
    let url = match command {
        "about-website" => Some(SITE),
        "about-source" => Some(SOURCE),
        "about-issues" => Some(ISSUES),
        "about-support" => Some(SUPPORT),
        "about-releases" => Some(RELEASES),
        "about-manual" => Some(tr(lang, MANUAL_RU, MANUAL_EN)),
        _ => None,
    };
    if let Some(url) = url {
        return match open(url) {
            Ok(()) => json!({"ok": {"url": url}}),
            Err(error) => json!({"error": error}),
        };
    }
    if command == "about-history" {
        let text = tr(
            lang,
            "0.2.1 — 87 инструментов, новые расчёты геостатистики, разрезов, гидрологии и линеаментов.\n0.2.0 — 65 автономных инструментов, восемь расчётов и примеров по линеаментам.\n0.1.33 — числовые разделы в панели инструментов, упрощённая вкладка, сведения о модуле.\n0.1.32 — 26 файловых инструментов.\n0.1.31 — профили разреза и манифест ролей без QGIS.\n0.1.30 — геологическая модель, гидрология и полный обмен LandXML через QGIS.",
            "0.2.1 — 87 tools including geostatistics, sections, hydrology and structural analysis.\n0.2.0 — 65 standalone tools including eight lineament tools.\n0.1.33 — numbered tool sections, a simpler ribbon and an About panel.\n0.1.32 — 26 file-based tools.\n0.1.31 — section profiles and a role manifest without QGIS.\n0.1.30 — geological modelling, hydrology and full LandXML workflows through QGIS.",
        );
        return json!({"ok":{"text":text,"panel":{"items":{"details":{"label":tr(lang,"История изменений","Changes"),"text":text}}}}});
    }
    if command == "about-journal" {
        let text = tr(
            lang,
            "Результаты расчётов и сообщения смотри в RustGIS → История → Запуски инструментов. Для команд вкладки открой «Журнал сессии» и введи в поиск plugin:isoliner.",
            "See calculation results and messages in RustGIS → History → Tool runs. For ribbon commands, open Session log and filter by plugin:isoliner.",
        );
        return json!({"ok":{"text":text,"panel":{"items":{"details":{"label":tr(lang,"Журнал RustGIS","RustGIS history"),"text":text}}}}});
    }
    let version = env!("CARGO_PKG_VERSION");
    let host_version = host
        .call("host.info", json!({}))
        .ok()
        .and_then(|info| info["rustgis"].as_str().map(str::to_owned));
    let mut build = format!(
        "Isoliner {version}\n{}",
        tr(lang, "© ООО «Информ++»", "© Inform++ LLC")
    );
    if let Some(value) = host_version {
        build.push_str(&format!("\nRustGIS {value}"));
    }
    let summary = format!(
        "{}\n{} {tools} · Apache-2.0\n{} {reference_version}",
        tr(
            lang,
            "Геостатистика, изолинии, разрезы и гидрология для RustGIS.",
            "Geostatistics, contours, cross-sections and hydrology for RustGIS."
        ),
        tr(lang, "Инструментов в панели", "Tools in the Tools pane"),
        tr(lang, "Модуль QGIS для сверки", "QGIS reference module"),
    );
    json!({"ok":{
        "text": format!("{build}\n{summary}"),
        "version":version, "tools":tools, "reference_version":reference_version,
        "panel":{"items":{
            "build":{"text":build}, "summary":{"text":summary},
            "details":{"label":tr(lang,"Руководство","Manual"),
                "text":tr(lang,"«Справка Isoliner» открывает руководство по RustGIS и указатель инструментов без интернета. PDF содержит описание методов Isoliner и примеры из QGIS.",
                    "Isoliner Help opens the RustGIS guide and tool reference offline. The PDF describes Isoliner methods and includes QGIS examples.")},
        }}
    }})
}
