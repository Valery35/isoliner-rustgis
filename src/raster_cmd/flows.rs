use super::{NODATA, add_raster, export_raster_as, run_dir, t};
use crate::{dem_merge::ResampleRule, geotiff, hydro, warp};
use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};

fn add_points(
    host: &mut dyn Call,
    name: &str,
    features: Vec<J>,
    epsg: Option<u16>,
) -> Result<(), String> {
    let mut fc = json!({"type":"FeatureCollection","features":features});
    if let Some(code) = epsg {
        fc["crs"] = json!({"type":"name","properties":{"name":format!("EPSG:{code}")}});
    }
    host.call("host.addLayer", json!({"name":name,"geojson":fc}))?;
    Ok(())
}

pub(crate) fn darcy(host: &mut dyn Call, p: &J, lang: Lang) -> Result<J, String> {
    let layer = p["input"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("Select a head raster")?;
    let properties = [
        (
            "k",
            t(lang, "Скорость фильтрации", "Darcy flux"),
            "flux",
            "m/day",
        ),
        (
            "transmissivity",
            t(lang, "Расход через ширину", "Discharge per width"),
            "flux_width",
            "m2/day",
        ),
    ];
    if !properties
        .iter()
        .any(|(key, _, _, _)| p[*key].as_str().is_some_and(|s| !s.trim().is_empty()))
    {
        return Err("Select a K or T raster".into());
    }
    let dir = run_dir("darcy-flux")?;
    let grid = export_raster_as(host, layer, &dir, "head")?;
    let sigma = p["smooth"].as_f64().unwrap_or(0.);
    let step = p["step"].as_u64().unwrap_or(8);
    if !(0. ..=10.).contains(&sigma) || !(1..=200).contains(&step) {
        return Err("Use smoothing 0–10 and sample step 1–200".into());
    }
    if grid.mask.iter().all(|&missing| missing) {
        return Err("Head raster has no data".into());
    }
    let head = hydro::smooth_head(&grid.z, &grid.mask, grid.width, grid.height, sigma, NODATA);
    let (grad, az) = hydro::head_gradient(
        &head,
        grid.width,
        grid.height,
        grid.cell.0,
        grid.cell.1,
        NODATA,
    );
    let logged = p["log_input"].as_bool().unwrap_or(false);
    let mut outputs = Vec::new();
    let mut samples = Vec::new();
    let (ox, oy) = grid.origin();
    for (key, name, kind, units) in properties {
        let Some(layer) = p[key].as_str().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let property = export_raster_as(host, layer, &dir, key)?;
        if !grid.same_crs(&property) {
            return Err("Head and property rasters need the same CRS".into());
        }
        let values = if grid.same_grid(&property) {
            property
                .z
                .iter()
                .zip(&property.mask)
                .map(|(&z, &m)| if m { f64::NAN } else { z })
                .collect()
        } else {
            warp::resample(&property, &grid, ResampleRule::Bilinear)
        };
        let flux = grad
            .iter()
            .zip(values)
            .map(|(&g, v)| {
                if g == NODATA {
                    return NODATA as f32;
                }
                let q = (g * if logged { v.exp() } else { v }) as f32;
                if q.is_finite() { q } else { NODATA as f32 }
            })
            .collect::<Vec<_>>();
        if outputs.is_empty() {
            for r in (0..grid.height).step_by(step as usize) {
                for c in (0..grid.width).step_by(step as usize) {
                    let i = r * grid.width + c;
                    if flux[i] == NODATA as f32 || az[i] == NODATA || !az[i].is_finite() {
                        continue;
                    }
                    samples.push(json!({"type":"Feature","geometry":{"type":"Point","coordinates":[ox+(c as f64+0.5)*grid.cell.0,oy-(r as f64+0.5)*grid.cell.1]},"properties":{"az":az[i],"q":flux[i],"kind":kind,"units":units}}));
                }
            }
        }
        outputs.push((name, flux));
    }
    outputs.push((
        t(lang, "Направление потока", "Flow direction"),
        az.into_iter().map(|v| v as f32).collect(),
    ));
    for (name, data) in &outputs {
        geotiff::write_like(&dir.join(format!("{name}.tif")), &grid, data, NODATA)?;
    }
    for (name, _) in &outputs {
        add_raster(host, &dir.join(format!("{name}.tif")))?;
    }
    let mut messages = vec![format!(
        "{}: {}",
        t(lang, "Векторов потока", "Flow samples"),
        samples.len()
    )];
    if !samples.is_empty() {
        if let Some(code) = grid.epsg() {
            add_points(
                host,
                t(lang, "Векторы потока", "Flow vectors"),
                samples,
                Some(code),
            )?;
        } else {
            messages.push(
                t(
                    lang,
                    "Для слоя векторов требуется код EPSG растра.",
                    "Flow vector layer requires a raster EPSG code.",
                )
                .into(),
            );
        }
    }
    Ok(json!({"report":messages.join("\n"),"messages":messages}))
}

pub(crate) fn trough(host: &mut dyn Call, p: &J, lang: Lang) -> Result<J, String> {
    let value = |k: &str, d: f64| p[k].as_f64().unwrap_or(d);
    let (depth, length, width, eta, cell) = (
        value("depth", 350.),
        value("length", 1200.),
        value("width", 900.),
        value("eta", 1.),
        value("cell", 5.),
    );
    let (period, previous) = (value("period", 12.), value("previous", 0.9));
    let epsg = p["epsg"].as_u64().unwrap_or(32640);
    if !((32601..=32660).contains(&epsg) || (32701..=32760).contains(&epsg)) {
        return Err("Select a WGS 84 UTM EPSG code".into());
    }
    if [depth, length, width].iter().any(|v| *v < 10.)
        || eta < 0.001
        || cell < 0.5
        || period < 0.1
        || !(0. ..=0.999).contains(&previous)
    {
        return Err("Invalid trough parameters".into());
    }
    let cot = |degrees: f64| degrees.to_radians().tan().recip();
    let boundary = if p["temporary"].as_bool().unwrap_or(false) {
        65.
    } else {
        55.
    };
    let half = crate::subsidence::half_trough_length(depth, boundary, 55.);
    let plate = [
        (length / 2. - cot(55.) * depth).max(0.),
        (width / 2. - cot(55.) * depth).max(0.),
    ];
    let nx = (2.2 * (length / 2. + cot(boundary) * depth) / cell).ceil() as usize;
    let ny = (2.2 * (width / 2. + cot(boundary) * depth) / cell).ceil() as usize;
    if nx.saturating_mul(ny) > 16_000_000 {
        return Err("Increase cell size: raster exceeds 16 million cells".into());
    }
    let cx = value("x", 500000.);
    let cy = value("y", 6500000.);
    let step = value("step", 0.);
    if step < 0. {
        return Err("Benchmark step must be nonnegative".into());
    }
    let step = if step == 0. { half / 10. } else { step };
    if (half + plate[0].max(plate[1])) / step > 25000. {
        return Err("Increase benchmark step".into());
    }
    let rate = (1. - previous) * 12. / period;
    let s = |x: f64, b: f64| crate::subsidence::trough_shape(((x.abs() - b) / half).clamp(0., 1.));
    let line = (0..nx)
        .map(|c| s((c as f64 + 0.5 - nx as f64 / 2.) * cell, plate[0]))
        .collect::<Vec<_>>();
    let mut data = Vec::with_capacity(nx * ny);
    for r in 0..ny {
        let y = s((r as f64 + 0.5 - ny as f64 / 2.) * cell, plate[1]);
        data.extend(line.iter().map(|x| (-1000. * eta * x * y) as f32));
    }
    let mut grid = geotiff::Grid::from_geotransform(
        nx,
        ny,
        cx - nx as f64 * cell / 2.,
        cy - ny as f64 * cell / 2.,
        cell,
    );
    grid.set_utm(epsg as u16);
    let dir = run_dir("subsidence-demo")?;
    let displacement = dir.join(format!(
        "{}.tif",
        t(lang, "Демо-мульда — оседание", "Demo trough displacement")
    ));
    let velocity = dir.join(format!(
        "{}.tif",
        t(lang, "Демо-мульда — скорость", "Demo trough rate")
    ));
    geotiff::write_like(&displacement, &grid, &data, NODATA)?;
    for v in &mut data {
        *v = (f64::from(*v) * rate) as f32;
    }
    geotiff::write_like(&velocity, &grid, &data, NODATA)?;
    let mut features = Vec::new();
    for (axis, profile) in ["I-I", "II-II"].iter().enumerate() {
        let mut positions = vec![0.];
        for i in -((plate[axis] / step).floor() as i32)..=(half / step + 1e-6 / step).floor() as i32
        {
            let d = plate[axis] + f64::from(i) * step;
            if d > 1e-6 {
                positions.extend([-d, d]);
            }
        }
        positions.sort_by(f64::total_cmp);
        for (i, d) in positions.into_iter().enumerate() {
            let e = -1000. * eta * s(d, plate[axis]);
            let round = |v: f64| (1000. * v).round() / 1000.;
            let (x, y) = if axis == 0 {
                (cx + d, cy)
            } else {
                (cx, cy + d)
            };
            features.push(json!({"type":"Feature","geometry":{"type":"Point","coordinates":[x,y]},"properties":{"profile":profile,"order":i+1,"reper":format!("{profile}-{}",i+1),"eta_mm":round(e),"eta_prev_mm":round(e*previous),"rate_mm_y":round(e*rate),"z":(((d.abs()-plate[axis])/half).clamp(0.,1.)*10000.).round()/10000.}}));
        }
    }
    add_raster(host, &displacement)?;
    add_raster(host, &velocity)?;
    let count = features.len();
    add_points(
        host,
        t(lang, "Реперы профильных линий", "Profile benchmarks"),
        features,
        Some(epsg as u16),
    )?;
    let mut messages = vec![format!(
        "{nx} × {ny}, L = {half:.2} m, {}: {count}",
        t(lang, "реперов", "benchmarks")
    )];
    if length.min(width) / depth < 1.4 {
        messages.push(
            t(
                lang,
                "Неполная подработка. Пример использует формулу полной подработки.",
                "Partial extraction. The demo uses the full-extraction formula.",
            )
            .into(),
        );
    }
    Ok(json!({"report":messages.join("\n"),"messages":messages}))
}
