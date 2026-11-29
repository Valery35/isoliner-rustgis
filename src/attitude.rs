use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};

#[derive(Clone, Copy)]
struct Fit {
    dip: f64,
    az: f64,
    planar: f64,
    rms: f64,
}

fn fit(points: &[[f64; 3]], minimum: f64) -> Result<Fit, &'static str> {
    if points.len() < 3 {
        return Err("Fewer than three vertices with elevations");
    }
    if points.iter().all(|p| p[2] == points[0][2]) {
        return Err("All elevations are equal");
    }
    let n = points.len() as f64;
    let reference = points[0];
    let centre: [f64; 3] =
        std::array::from_fn(|k| points.iter().map(|p| p[k] - reference[k]).sum::<f64>() / n);
    let mut m = [[0.; 3]; 3];
    for p in points {
        let d: [f64; 3] = std::array::from_fn(|k| p[k] - reference[k] - centre[k]);
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += d[i] * d[j];
            }
        }
    }
    let mut axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let scale = m[0][0] + m[1][1] + m[2][2];
    if scale <= 0. || !scale.is_finite() {
        return Err("Degenerate coordinates");
    }
    // Jacobi rotations of the symmetric scatter matrix.
    for _ in 0..30 {
        let mut pair = (0, 1);
        for (a, b) in [(0, 2), (1, 2)] {
            if m[a][b].abs() > m[pair.0][pair.1].abs() {
                pair = (a, b);
            }
        }
        let (a, b) = pair;
        let v = m[a][b];
        if v.abs() <= scale * 1e-15 {
            break;
        }
        let theta = 0.5 * (2. * v).atan2(m[b][b] - m[a][a]);
        let (s, c) = theta.sin_cos();
        let (aa, bb) = (m[a][a], m[b][b]);
        m[a][a] = c * c * aa - 2. * s * c * v + s * s * bb;
        m[b][b] = s * s * aa + 2. * s * c * v + c * c * bb;
        m[a][b] = 0.;
        m[b][a] = 0.;
        for k in 0..3 {
            if k != a && k != b {
                let (ka, kb) = (m[k][a], m[k][b]);
                m[k][a] = c * ka - s * kb;
                m[a][k] = m[k][a];
                m[k][b] = s * ka + c * kb;
                m[b][k] = m[k][b];
            }
        }
        for row in &mut axes {
            let (x, y) = (row[a], row[b]);
            row[a] = c * x - s * y;
            row[b] = s * x + c * y;
        }
    }
    let mut order = [0, 1, 2];
    order.sort_by(|&a, &b| m[a][a].total_cmp(&m[b][b]));
    let (a, b) = (order[0], order[1]);
    let (lo, mid) = (m[a][a].max(0.), m[b][b]);
    if mid <= scale * 1e-14 {
        return Err("The trace is collinear");
    }
    let planar = (1. - lo / mid).clamp(0., 1.);
    if planar < minimum {
        return Err("The trace does not determine a plane");
    }
    let sign = if axes[2][a] < 0. { -1. } else { 1. };
    let [x, y, z] = axes.map(|row| row[a] * sign);
    let dip = x.hypot(y).atan2(z).to_degrees();
    let az = if x.hypot(y) < 1e-12 {
        0.
    } else {
        x.atan2(y).to_degrees().rem_euclid(360.)
    };
    Ok(Fit {
        dip,
        az,
        planar,
        rms: (lo / n).sqrt(),
    })
}

fn fit_trace(points: &[[f64; 3]], window: usize, min: f64) -> Result<Fit, &'static str> {
    if window == 0 {
        return fit(points, min);
    }
    let fits = points
        .windows(window.max(3))
        .filter_map(|p| fit(p, min).ok())
        .collect::<Vec<_>>();
    if fits.is_empty() {
        return Err("No window determines a plane");
    }
    let (mut x, mut y, mut weight, mut dip, mut planar, mut rms) =
        (0., 0., 0., 0., 0.0_f64, 0.0_f64);
    for r in fits {
        let (s, c) = r.az.to_radians().sin_cos();
        x += s;
        y += c;
        weight += r.planar;
        dip += r.dip * r.planar;
        planar = planar.max(r.planar);
        rms = rms.max(r.rms);
    }
    Ok(Fit {
        dip: dip / if weight > 0. { weight } else { 1. },
        az: x.atan2(y).to_degrees().rem_euclid(360.),
        planar,
        rms,
    })
}

pub(crate) fn run(host: &mut dyn Call, p: &J, lang: Lang) -> Result<J, String> {
    let layer = p["input"].as_str().ok_or("Select trace lines")?;
    let minimum = p["min_planarity"].as_f64().unwrap_or(0.15);
    let window = p["window"].as_u64().unwrap_or(0) as usize;
    if !(0. ..=1.).contains(&minimum) {
        return Err("Planarity must be between zero and one".into());
    }
    let fc = host.call("host.features", json!({"layer":layer,"crs":"layer"}))?;
    let crs = fc["crs"].clone();
    if crs.is_null() {
        return Err("The trace layer must use a projected CRS in metres".into());
    }
    let rows = fc["features"].as_array().ok_or("Missing trace features")?;
    let (mut fitted, mut skipped) = (Vec::new(), Vec::new());
    for row in rows {
        let geom = &row["geometry"];
        // RustGIS may return XY even when the import retained the source elevations.
        let saved: Vec<Option<f64>> = row["properties"]["landxml_z"]
            .as_str()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        let mut index = 0;
        let mut xyz = Vec::new();
        let mut add = |part: &J| {
            if let Some(vertices) = part.as_array() {
                for v in vertices {
                    let z = v[2]
                        .as_f64()
                        .or_else(|| saved.get(index).copied().flatten());
                    index += 1;
                    if let (Some(x), Some(y), Some(z)) = (v[0].as_f64(), v[1].as_f64(), z) {
                        xyz.push([x, y, z]);
                    }
                }
            }
        };
        match geom["type"].as_str() {
            Some("LineString") => add(&geom["coordinates"]),
            Some("MultiLineString") => {
                if let Some(parts) = geom["coordinates"].as_array() {
                    for part in parts {
                        add(part);
                    }
                }
            }
            _ => continue,
        }
        let mut feature = row.clone();
        if !feature["properties"].is_object() {
            feature["properties"] = json!({});
        }
        if geom["type"] == "LineString" && xyz.len() == index {
            feature["geometry"]["coordinates"] = json!(xyz);
        }
        match fit_trace(&xyz, window, minimum) {
            Ok(f) => {
                let round = |v: f64, s: f64| (v * s).round() / s;
                for (key, value) in [
                    ("dip", json!(round(f.dip, 1000.))),
                    ("dip_az", json!(round(f.az, 1000.) % 360.)),
                    ("planar", json!(round(f.planar, 10000.))),
                    ("rms", json!(round(f.rms, 10000.))),
                    ("n_pts", json!(xyz.len())),
                ] {
                    feature["properties"][key] = value;
                }
                fitted.push(feature);
            }
            Err(reason) => {
                feature["properties"]["reason"] = json!(reason);
                skipped.push(feature);
            }
        }
    }
    let (good, bad) = (fitted.len(), skipped.len());
    let names = match lang {
        Lang::Ru => ["Следы с элементами залегания", "Следы без залегания"],
        Lang::En => ["Trace attitudes", "Rejected traces"],
    };
    for (name, features) in names.into_iter().zip([fitted, skipped]) {
        if !features.is_empty() {
            host.call("host.addLayer",json!({"name":name,"geojson":{"type":"FeatureCollection","features":features,"crs":crs}}))?;
        }
    }
    let message = format!("{}: {good}, {}: {bad}", names[0], names[1]);
    Ok(json!({"report":message,"messages":[message]}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plane_dips_west_and_collinear_trace_is_rejected() {
        let points = [[0., 0., 0.], [1., 0., 1.], [1., 1., 1.], [0., 1., 0.]];
        let f = fit(&points, 0.15).unwrap();
        assert!((f.dip - 45.).abs() < 1e-9);
        assert!((f.az - 270.).abs() < 1e-9);
        assert!(fit(&[[0., 0., 0.], [1., 1., 1.], [2., 2., 2.]], 0.).is_err());
    }
}
