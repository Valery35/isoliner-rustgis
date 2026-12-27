//! Planar segment analysis. Coordinates must use the same projected CRS.
use crate::{geotiff, raster_cmd::run_dir};
use serde_json::{Value as J, json};
use std::{fs, path::Path};
type P = [f64; 2];
type S = [P; 2];
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len([a, b]: S) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn az([a, b]: S) -> f64 {
    (b[0] - a[0])
        .atan2(b[1] - a[1])
        .to_degrees()
        .rem_euclid(180.)
}
fn intersection([a, b]: S, [c, d]: S) -> Option<P> {
    let r = sub(b, a);
    let s = sub(d, c);
    let det = cross(r, s);
    if det.abs() <= 1e-12 * len([a, b]) * len([c, d]) {
        return None;
    }
    let t = cross(sub(c, a), s) / det;
    let u = cross(sub(c, a), r) / det;
    ((0. ..=1.).contains(&t) && (0. ..=1.).contains(&u))
        .then_some([a[0] + t * r[0], a[1] + t * r[1]])
}
fn feature(kind: &str, c: J, props: J) -> J {
    json!({"type":"Feature","geometry":{"type":kind,"coordinates":c},"properties":props})
}
fn line(s: S) -> J {
    feature(
        "LineString",
        json!(s),
        json!({"azimuth":az(s),"length":len(s)}),
    )
}
fn segments(p: &J, key: &str) -> Result<(Vec<S>, J), String> {
    let data: J = serde_json::from_slice(
        &fs::read(p[key].as_str().ok_or("GeoJSON required")?).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let crs = data["crs"].clone();
    if crs.to_string().contains("4326") || crs.to_string().contains("CRS84") {
        return Err("Use projected coordinates".into());
    }
    let mut out = vec![];
    for f in data["features"]
        .as_array()
        .ok_or("Expected FeatureCollection")?
    {
        let g = &f["geometry"];
        let c = &g["coordinates"];
        let paths = match g["type"].as_str() {
            Some("LineString") => vec![c],
            Some("MultiLineString" | "Polygon") => {
                c.as_array().ok_or("Invalid coordinates")?.iter().collect()
            }
            Some("MultiPolygon") => c
                .as_array()
                .ok_or("Invalid polygons")?
                .iter()
                .flat_map(|x| x.as_array().into_iter().flatten())
                .collect(),
            _ => return Err("Expected lines or polygons".into()),
        };
        for path in paths {
            let mut prev = None;
            for xy in path.as_array().ok_or("Invalid path")? {
                let pt = [
                    xy[0].as_f64().ok_or("Invalid X")?,
                    xy[1].as_f64().ok_or("Invalid Y")?,
                ];
                if let Some(a) = prev
                    && a != pt
                {
                    out.push([a, pt]);
                }
                prev = Some(pt);
            }
        }
    }
    if out.is_empty() {
        return Err("No segments".into());
    }
    Ok((out, crs))
}
// Split at polygon boundaries and classify each open interval, including holes.
fn clip(mut ss: Vec<S>, fc: &J) -> Result<Vec<S>, String> {
    let mut budget = 30_000_000usize;
    for f in fc["features"]
        .as_array()
        .ok_or("Expected polygon collection")?
    {
        let g = &f["geometry"];
        let coords = &g["coordinates"];
        let polys = match g["type"].as_str() {
            Some("Polygon") => vec![coords],
            Some("MultiPolygon") => coords
                .as_array()
                .ok_or("Invalid polygons")?
                .iter()
                .collect(),
            _ => return Err("Use polygon masks".into()),
        };
        for poly in polys {
            let mut edges = Vec::new();
            for ring in poly.as_array().ok_or("Invalid polygon")? {
                let pts = ring.as_array().ok_or("Invalid ring")?;
                if pts.len() < 4 || pts.first() != pts.last() {
                    return Err("Expected closed rings".into());
                }
                for pair in pts.windows(2) {
                    let xy = |p: &J| -> Result<P, String> {
                        Ok([
                            p[0].as_f64().ok_or("Invalid X")?,
                            p[1].as_f64().ok_or("Invalid Y")?,
                        ])
                    };
                    edges.push([xy(&pair[0])?, xy(&pair[1])?]);
                }
            }
            if edges.is_empty() {
                return Err("Empty polygon".into());
            }
            let mut next = vec![];
            for [a, b] in ss {
                let r = sub(b, a);
                let k = usize::from(r[1].abs() > r[0].abs());
                let point = |t: f64| [a[0] + t * r[0], a[1] + t * r[1]];
                let mut cuts = vec![0., 1.];
                budget = budget
                    .checked_sub(edges.len())
                    .ok_or("Reduce mask complexity")?;
                for &e in &edges {
                    if let Some(p) = intersection([a, b], e) {
                        cuts.push(((p[k] - a[k]) / r[k]).clamp(0., 1.));
                    } else if cross(r, sub(e[0], a)) == 0. && cross(r, sub(e[1], a)) == 0. {
                        for q in e {
                            cuts.push(((q[k] - a[k]) / r[k]).clamp(0., 1.));
                        }
                    }
                }
                cuts.sort_by(f64::total_cmp);
                for t in cuts.windows(2) {
                    if t[1] - t[0] <= 1e-12 {
                        continue;
                    }
                    budget = budget
                        .checked_sub(edges.len())
                        .ok_or("Reduce mask complexity")?;
                    let p = point((t[0] + t[1]) / 2.);
                    let mut inside = false;
                    for &[u, v] in &edges {
                        if cross(sub(p, u), sub(v, u)) == 0.
                            && (0..2).all(|k| p[k] >= u[k].min(v[k]) && p[k] <= u[k].max(v[k]))
                        {
                            inside = true;
                            break;
                        }
                        if (u[1] > p[1]) != (v[1] > p[1])
                            && p[0] < u[0] + (p[1] - u[1]) * (v[0] - u[0]) / (v[1] - u[1])
                        {
                            inside = !inside;
                        }
                    }
                    if !inside {
                        next.push([point(t[0]), point(t[1])]);
                    }
                }
            }
            ss = next;
        }
    }
    Ok(ss)
}
#[test]
fn road_mask_with_hole() {
    let fc = json!({"features":[{"geometry":{"type":"Polygon","coordinates":[[[2,0],[8,0],[8,5],[2,5],[2,0]],[[4,1],[6,1],[6,4],[4,4],[4,1]]]}}]});
    let out = clip(vec![[[0., 2.], [10., 2.]]], &fc).unwrap();
    assert_eq!(out.len(), 3);
    assert_eq!(out.into_iter().map(len).sum::<f64>(), 6.);
}
fn shade(p: &J) -> Result<J, String> {
    let g = geotiff::read(Path::new(p["dem"].as_str().ok_or("GeoTIFF required")?))?;
    let (w, h) = (g.width, g.height);
    if w < 3 || h < 3 || !g.is_north_up() || g.epsg() == Some(4326) {
        return Err("Use a projected north-up grid, at least 3 x 3".into());
    }
    let mut z = vec![-9999f32; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if [i, i - 1, i + 1, i - w, i + w].iter().any(|&j| g.mask[j]) {
                continue;
            }
            let dx = (g.z[i + 1] - g.z[i - 1]) / (2. * g.cell.0);
            let dy = (g.z[i - w] - g.z[i + w]) / (2. * g.cell.1);
            let a = p["azimuth"].as_f64().unwrap_or(315.).to_radians();
            z[i] = (255. * (1. - dx * a.sin() - dy * a.cos())
                / (2. * (1. + dx * dx + dy * dy)).sqrt())
            .clamp(0., 255.) as f32;
        }
    }
    let path = run_dir("shade")?.join("shade.tif");
    geotiff::write_like(&path, &g, &z, -9999.)?;
    Ok(json!({"messages":[path]}))
}
pub fn run(cmd: &str, p: &J) -> Result<J, String> {
    if cmd == "lineament-shade" {
        return shade(p);
    }
    let (ss, crs) = if cmd == "lineament-demo" {
        (
            vec![
                [[0., 50.], [100., 50.]],
                [[50., 0.], [50., 100.]],
                [[0., 0.], [100., 100.]],
            ],
            json!({"type":"name","properties":{"name":"EPSG:3857"}}),
        )
    } else {
        segments(p, "lines")?
    };
    let mut out = vec![];
    match cmd {
        "lineament-demo" | "lineament-extract" => {
            let min = p["minimum"].as_f64().unwrap_or(0.);
            out.extend(ss.iter().copied().filter(|&s| len(s) >= min).map(line));
        }
        "lineament-merge" => {
            let mut active = ss.into_iter().map(Some).collect::<Vec<_>>();
            type Key = [u64; 2];
            let key = |a: P| a.map(|v| if v == 0. { 0 } else { v.to_bits() });
            let mut graph = std::collections::BTreeMap::<Key, Vec<usize>>::new();
            for (i, s) in active.iter().enumerate() {
                for &pt in s.iter().flatten() {
                    graph.entry(key(pt)).or_default().push(i);
                }
            }
            let vertices = graph.keys().copied().collect::<Vec<_>>();
            for v in vertices {
                let [i, j] = graph[&v][..] else { continue };
                if i == j {
                    continue;
                }
                let (Some(a), Some(b)) = (active[i], active[j]) else {
                    continue;
                };
                let outer = |s: S| if key(s[0]) == v { s[1] } else { s[0] };
                let joined = [outer(a), outer(b)];
                if len(joined) < len(a).max(len(b))
                    || cross(sub(a[1], a[0]), sub(b[1], b[0])).abs() > 1e-10 * len(a) * len(b)
                {
                    continue;
                }
                active[i] = Some(joined);
                active[j] = None;
                if let Some(edges) = graph.get_mut(&key(joined[1])) {
                    for e in edges {
                        if *e == j {
                            *e = i
                        }
                    }
                }
            }
            out.extend(active.into_iter().flatten().map(line));
        }
        "lineament-nodes" => {
            if ss.len() > 6000 {
                return Err("Select at most 6000 segments".into());
            }
            let mut nodes = std::collections::BTreeMap::new();
            for (i, &s) in ss.iter().enumerate() {
                for &b in &ss[..i] {
                    if let Some(pt) = intersection(s, b) {
                        let key = pt.map(|x| (x * 1e6).round() as i64);
                        let v = nodes.entry(key).or_insert((pt, 0));
                        v.1 += 1;
                        if nodes.len() > 250000 {
                            return Err("Too many nodes".into());
                        }
                    }
                }
            }
            for (_, (pt, count)) in nodes {
                out.push(feature("Point", json!(pt), json!({"pairs":count})));
            }
        }
        "lineament-rose" => {
            let mut bins = [(0usize, 0.); 18];
            for &s in &ss {
                let b = &mut bins[(az(s) / 10.) as usize % 18];
                b.0 += 1;
                b.1 += len(s);
            }
            let mut csv = String::from("from_deg,to_deg,count,length\n");
            for (i, (n, l)) in bins.iter().enumerate() {
                csv.push_str(&format!("{},{},{n},{l}\n", 10 * i, 10 * i + 10));
            }
            let path = run_dir(cmd)?.join("rose.csv");
            fs::write(&path, csv).map_err(|e| e.to_string())?;
            return Ok(json!({"messages":[path]}));
        }
        "lineament-density" | "lineament-anomaly" => {
            let ss = if let Some(path) = p["mask"].as_str().filter(|s| !s.is_empty()) {
                let fc: J = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
                if fc["crs"] != crs {
                    return Err("Mask CRS mismatch".into());
                }
                clip(ss, &fc)?
            } else {
                ss
            };
            let size = p["cell"].as_f64().unwrap_or(50.);
            if size <= 0. {
                return Err("Positive cell size required".into());
            }
            let mut cells = std::collections::BTreeMap::new();
            let mut work = 0;
            for &[a, b] in &ss {
                let mut cuts = vec![0., 1.];
                for k in 0..2 {
                    let lo = (a[k].min(b[k]) / size).floor();
                    let hi = (a[k].max(b[k]) / size).floor();
                    if !lo.is_finite()
                        || !hi.is_finite()
                        || lo.abs().max(hi.abs()) > 1e12
                        || hi - lo > 250000.
                    {
                        return Err("Increase cell size".into());
                    }
                    for n in lo as i64 + 1..=hi as i64 {
                        cuts.push((n as f64 * size - a[k]) / (b[k] - a[k]));
                    }
                }
                work += cuts.len();
                if work > 1000000 {
                    return Err("Increase cell size".into());
                }
                cuts.sort_by(f64::total_cmp);
                for t in cuts.windows(2) {
                    if t[1] <= t[0] {
                        continue;
                    }
                    let index = |k: usize| {
                        ((a[k] + (b[k] - a[k]) * (t[0] + t[1]) / 2.) / size).floor() as i64
                    };
                    let cell = cells.entry((index(0), index(1))).or_insert([0f64; 4]);
                    let part = len([a, b]) * (t[1] - t[0]);
                    let angle = 2. * az([a, b]).to_radians();
                    cell[0] += part;
                    cell[1] += part * angle.cos();
                    cell[2] += part * angle.sin();
                }
            }
            let anomaly = cmd == "lineament-anomaly";
            let weights =
                ["length_w", "node_w", "direction_w"].map(|k| p[k].as_f64().unwrap_or(1.));
            let total = weights.iter().sum::<f64>();
            if anomaly {
                if total <= 0. || weights.iter().any(|&v| v < 0.) {
                    return Err("Use nonnegative weights with a positive sum".into());
                }
                if ss.len() > 6000 {
                    return Err("Select at most 6000 segments".into());
                }
                let mut seen = std::collections::BTreeSet::new();
                for (i, &s) in ss.iter().enumerate() {
                    for &b in &ss[..i] {
                        if let Some(pt) = intersection(s, b)
                            && seen.insert(pt.map(|x| (x * 1e6).round() as i64))
                        {
                            let key = pt.map(|x| (x / size).floor() as i64);
                            if let Some(v) = cells.get_mut(&(key[0], key[1])) {
                                v[3] += 1.;
                            }
                            if seen.len() > 250000 {
                                return Err("Too many nodes".into());
                            }
                        }
                    }
                }
            }
            let peak = |k: usize| cells.values().map(|v| v[k]).fold(0., f64::max);
            let max_length = peak(0);
            let max_nodes = peak(3).max(1.);
            for ((i, j), [l, u, v, n]) in cells {
                let mut props = json!({"length":l,"density":l/(size*size)});
                if anomaly {
                    let spread = (1. - u.hypot(v) / l).clamp(0., 1.);
                    let index = 100.
                        * (weights[0] * l / max_length
                            + weights[1] * n / max_nodes
                            + weights[2] * spread)
                        / total;
                    props["nodes"] = json!(n);
                    props["dispersion"] = json!(spread);
                    props["index"] = json!(index);
                }
                let (x, y) = (i as f64 * size, j as f64 * size);
                out.push(feature(
                    "Polygon",
                    json!([[
                        [x, y],
                        [x + size, y],
                        [x + size, y + size],
                        [x, y + size],
                        [x, y]
                    ]]),
                    props,
                ));
            }
        }
        "lineament-compare" => {
            let (other, c) = segments(p, "reference")?;
            if c != crs {
                return Err("CRS mismatch".into());
            }
            if other.len().saturating_mul(ss.len()) > 20000000 {
                return Err("Reduce input size".into());
            }
            for &s in &ss {
                let d = other
                    .iter()
                    .map(|&b| {
                        let diff = (az(b) - az(s)).abs();
                        diff.min(180. - diff)
                    })
                    .fold(90., f64::min);
                out.push(feature(
                    "LineString",
                    json!(s),
                    json!({"min_angle":d,"azimuth":az(s)}),
                ))
            }
        }
        _ => return Err("Unknown analysis".into()),
    }
    let mut fc = json!({"type":"FeatureCollection","features":out});
    if !crs.is_null() {
        fc["crs"] = crs;
    }
    let path = run_dir(cmd)?.join("result.geojson");
    fs::write(&path, serde_json::to_vec(&fc).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(json!({"messages":[path]}))
}
#[test]
fn orientation_and_intersections() {
    let s = [[0., 0.], [2., 2.]];
    assert_eq!(az(s), 45.);
    assert_eq!(az([s[1], s[0]]), 45.);
    assert_eq!(intersection(s, [[0., 2.], [2., 0.]]), Some([1., 1.]));
    assert_eq!(intersection(s, s), None);
}
