use super::{NODATA, add_raster, export_raster_as, run_dir, t};
use crate::geotiff;
use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};

fn split_name(name: &str) -> Option<(&str, usize)> {
    let name = name.trim();
    let path = std::path::Path::new(name);
    let name = if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("tif") || s.eq_ignore_ascii_case("tiff"))
    {
        path.file_stem()?.to_str()?
    } else {
        name
    };
    let lower = name.to_lowercase();
    for (role, marks) in [
        (
            1,
            &[
                "_bottom",
                "_bot",
                "_подошва",
                "_podoshva",
                "-bottom",
                " bottom",
                "_низ",
            ][..],
        ),
        (
            0,
            &["_top", "_кровля", "_krovlya", "-top", " top", "_верх"][..],
        ),
    ] {
        if let Some(mark) = marks.iter().find(|mark| lower.ends_with(**mark)) {
            let bed = name.get(..name.len() - mark.len())?.trim();
            if !bed.is_empty() {
                return Some((bed, role));
            }
        }
    }
    None
}

pub(crate) fn check(host: &mut dyn Call, p: &J, lang: Lang) -> Result<J, String> {
    let list = p["layers"]
        .as_str()
        .ok_or("Enter raster layer names, ordered from top to bottom")?;
    let tolerance = p["tolerance"].as_f64().unwrap_or(0.1);
    let cut_tol = p["cut_tolerance"].as_f64().unwrap_or(0.5);
    if tolerance < 0. || cut_tol < 0. {
        return Err("Tolerances must be nonnegative".into());
    }
    let mut beds: Vec<(&str, [Option<&str>; 2])> = Vec::new();
    let mut lines = Vec::new();
    for name in list
        .split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some((bed, role)) = split_name(name) else {
            lines.push(format!(
                "{name} — {}",
                t(
                    lang,
                    "суффикс роли не распознан",
                    "unrecognized role suffix"
                )
            ));
            continue;
        };
        if !beds.iter().any(|(code, _)| code.eq_ignore_ascii_case(bed)) {
            beds.push((bed, [None, None]));
        }
        if let Some((_, pair)) = beds
            .iter_mut()
            .find(|(code, _)| code.eq_ignore_ascii_case(bed))
        {
            if pair[role].is_none() {
                pair[role] = Some(name);
            } else {
                lines.push(format!(
                    "{name} — {}",
                    t(lang, "роль уже занята", "duplicate role")
                ));
            }
        }
    }
    let mut pairs = Vec::new();
    for (bed, pair) in beds {
        if let [Some(top), Some(bottom)] = pair {
            pairs.push((bed, top, bottom));
        } else {
            lines.push(format!(
                "{bed} — {}",
                t(lang, "неполная пара", "incomplete pair")
            ));
        }
    }
    if pairs.is_empty() {
        return Err(format!(
            "{}\n{}",
            t(
                lang,
                "Нет ни одной пары кровля–подошва",
                "No complete top/bottom pair"
            ),
            lines.join("\n")
        ));
    }
    let dir = run_dir("stack-check")?;
    let reference = export_raster_as(host, pairs[0].1, &dir, "top-0")?;
    let read = |host: &mut dyn Call, layer: &str, file: &str| -> Result<geotiff::Grid, String> {
        let grid = export_raster_as(host, layer, &dir, file)?;
        if !reference.same_crs(&grid) || !reference.same_grid(&grid) {
            return Err(format!(
                "{layer} — {}",
                t(
                    lang,
                    "пачке нужна общая сетка и СК",
                    "stack requires one grid and CRS"
                )
            ));
        }
        Ok(grid)
    };
    let mirror = p["mirror"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| read(host, s, "mirror"))
        .transpose()?;
    let mut zones = vec![NODATA as f32; reference.z.len()];
    let mut gap = zones.clone();
    let mut cut = vec![false; zones.len()];
    let mut upper_bottom: Option<geotiff::Grid> = None;
    let area = reference.cell.0 * reference.cell.1;
    for (i, (bed, top, bot)) in pairs.into_iter().enumerate() {
        let top = if i == 0 {
            reference.clone()
        } else {
            read(host, top, &format!("top-{i}"))?
        };
        let bot = read(host, bot, &format!("bottom-{i}"))?;
        let (mut zeros, mut negative, mut crossed) = (0, 0, 0);
        for j in 0..zones.len() {
            if !top.mask[j] {
                if let Some(m) = &mirror
                    && !m.mask[j]
                    && (top.z[j] - m.z[j]).abs() <= cut_tol
                {
                    cut[j] = true;
                }
                if let Some(upper) = &upper_bottom
                    && !upper.mask[j]
                {
                    let g = upper.z[j] - top.z[j];
                    let old = gap[j];
                    gap[j] = if old == NODATA as f32 {
                        g as f32
                    } else {
                        old.min(g as f32)
                    };
                    if g < -tolerance {
                        zones[j] = 3.;
                        crossed += 1;
                    }
                }
            }
            if !top.mask[j] && !bot.mask[j] {
                let thickness = top.z[j] - bot.z[j];
                let code = if thickness < -tolerance {
                    negative += 1;
                    2.
                } else if thickness.abs() <= tolerance {
                    zeros += 1;
                    1.
                } else {
                    0.
                };
                zones[j] = zones[j].max(code);
            }
        }
        lines.push(format!(
            "{bed} — {} {:.2}, {} {:.2}, {} {:.2}",
            t(lang, "выклинивание, м²", "pinch-out, m²"),
            zeros as f64 * area,
            t(lang, "отрицательная мощность, м²", "negative thickness, m²"),
            negative as f64 * area,
            t(
                lang,
                "перехлёст с верхним пластом, м²",
                "overlap with upper bed, m²"
            ),
            crossed as f64 * area
        ));
        upper_bottom = Some(bot);
    }
    for (code, c) in zones.iter_mut().zip(cut) {
        if c && *code == 1. {
            *code = 5.;
        }
    }
    let zone_path = dir.join(format!(
        "{}.tif",
        t(lang, "Зоны несогласованности", "Stack consistency zones")
    ));
    let gap_path = dir.join(format!(
        "{}.tif",
        t(lang, "Наименьший зазор", "Minimum bed gap")
    ));
    geotiff::write_like(&zone_path, &reference, &zones, NODATA)?;
    if gap.iter().any(|&v| v != NODATA as f32) {
        geotiff::write_like(&gap_path, &reference, &gap, NODATA)?;
    }
    add_raster(host, &zone_path)?;
    if gap_path.exists() {
        add_raster(host, &gap_path)?;
    }
    Ok(json!({"report":lines.join("\n"),"messages":lines}))
}
