use super::*;
use std::f64::consts::TAU;

fn detect(g: &Grid, lo: usize, hi: usize, min_arc: f64) -> Res<Vec<J>> {
    let (w, h) = (g.width, g.height);
    if lo < 3 || hi < lo || hi > w.max(h) * 2 || w < 5 || h < 5 {
        return Err("Check radius range (minimum three cells)".into());
    }
    if g.z.len().saturating_mul(hi - lo + 1) > 200_000_000 {
        return Err("Narrow radius range or crop DEM".into());
    }
    let mut mag = vec![0.; g.z.len()];
    let normal = |i: usize| {
        [
            (g.z[i + 1] - g.z[i - 1]) / 2.,
            (g.z[i + w] - g.z[i - w]) / 2.,
        ]
    };
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if [i, i - 1, i + 1, i - w, i + w].iter().any(|&j| g.mask[j]) {
                continue;
            }
            let [u, v] = normal(i);
            mag[i] = u.hypot(v);
        }
    }
    let mut sorted = mag.clone();
    let k = sorted.len() * 94 / 100;
    let cutoff = *sorted.select_nth_unstable_by(k, f64::total_cmp).1;
    let mut edges = vec![];
    for y in 2..h - 2 {
        for x in 2..w - 2 {
            let i = y * w + x;
            let m = mag[i];
            if m <= 0. || m < cutoff {
                continue;
            }
            let [u, v] = normal(i);
            let d = if u.abs() >= v.abs() { 1 } else { w };
            if m > mag[i - d] && m >= mag[i + d] {
                edges.push([x as f64, y as f64, u / m, v / m]);
            }
        }
    }
    let mut peaks = vec![];
    for radius in lo..=hi {
        let r = radius as f64;
        let mut votes = vec![0u32; w * h];
        for &[x, y, u, v] in &edges {
            for sign in [-r, r] {
                let (a, b) = (
                    (x + sign * u).round() as isize,
                    (y + sign * v).round() as isize,
                );
                if a < 0 || b < 0 || a >= w as isize || b >= h as isize {
                    continue;
                }
                for j in (b - 2).max(0)..=(b + 2).min(h as isize - 1) {
                    for i in (a - 2).max(0)..=(a + 2).min(w as isize - 1) {
                        votes[j as usize * w + i as usize] += 1;
                    }
                }
            }
        }
        for (i, &n) in votes.iter().enumerate() {
            if n < 6 || (n as f64) < r * 0.28 {
                continue;
            }
            let (x, y) = (i % w, i / w);
            if (y.saturating_sub(3)..=(y + 3).min(h - 1)).any(|b| {
                (x.saturating_sub(3)..=(x + 3).min(w - 1))
                    .any(|a| votes[b * w + a] > n || votes[b * w + a] == n && b * w + a < i)
            }) {
                continue;
            }
            peaks.push((n as f64 / r, x as f64, y as f64, r));
            if peaks.len().saturating_mul(edges.len()) > 60_000_000 {
                return Err("Too many candidate circles. Crop DEM".into());
            }
        }
    }
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut accepted: Vec<[f64; 3]> = vec![];
    let mut out = vec![];
    let (x0, y0) = g.origin();
    let cell = g.cell.0;
    for (_, mut a, mut b, mut r) in peaks {
        // Two least-squares updates on aligned radial gradients.
        for _ in 0..2 {
            let mut m = vec![vec![0.; 3]; 3];
            let mut rhs = vec![0.; 3];
            let mut n = 0;
            for &[x, y, u, v] in &edges {
                let (dx, dy) = (x - a, y - b);
                let d = dx.hypot(dy);
                if (d - r).abs() > 3. || (dx * u + dy * v).abs() <= 0.94 * d {
                    continue;
                }
                let row = [2. * dx, 2. * dy, 1.];
                n += 1;
                for i in 0..3 {
                    rhs[i] += row[i] * d * d;
                    for j in 0..3 {
                        m[i][j] += row[i] * row[j];
                    }
                }
            }
            if n < 6 {
                break;
            }
            if let Some(t) = crate::krige::solve(m, rhs) {
                a += t[0];
                b += t[1];
                r = (t[2] + t[0] * t[0] + t[1] * t[1]).max(0.).sqrt();
            }
        }
        if r < lo as f64 - 0.5
            || r > hi as f64 + 0.5
            || !(0. ..w as f64).contains(&a)
            || !(0. ..h as f64).contains(&b)
        {
            continue;
        }
        r = r.clamp(lo as f64, hi as f64);
        if accepted
            .iter()
            .any(|&[x, y, z]| (a - x).hypot(b - y) < 7. && (r - z).abs() < 6.)
        {
            continue;
        }
        let bins = ((TAU * r / 2.) as usize).clamp(24, 180);
        let mut hits = vec![false; bins];
        for &[x, y, u, v] in &edges {
            let (dx, dy) = (x - a, y - b);
            let d = dx.hypot(dy);
            if (d - r).abs() <= 2. && (dx * u + dy * v).abs() > 0.94 * d {
                hits[((dy.atan2(dx).rem_euclid(TAU) / TAU * bins as f64) as usize) % bins] = true;
            }
        }
        let (mut run, mut start, mut best) = (0, 0, 0);
        for j in 0..2 * bins {
            if hits[j % bins] || hits[(j + bins - 1) % bins] && hits[(j + 1) % bins] {
                run += 1;
            } else {
                run = 0
            }
            if run > best {
                best = run;
                start = j + 1 - run;
                if best == bins {
                    break;
                }
            }
        }
        if best == 0 || 100. * best as f64 / (bins as f64) < min_arc {
            continue;
        }
        accepted.push([a, b, r]);
        let (x, y) = (x0 + (a + 0.5) * cell, y0 - (b + 0.5) * cell);
        let coords = (0..=best)
            .map(|j| {
                let ang = TAU * ((start + j) % bins) as f64 / bins as f64;
                [x + cell * r * ang.cos(), y - cell * r * ang.sin()]
            })
            .collect::<Vec<_>>();
        out.push(json!({"type":"Feature","geometry":{"type":"LineString","coordinates":coords},"properties":{"cx":x,"cy":y,"radius_m":r*cell,"arc_deg":360.*best as f64/bins as f64,"support_pct":100.*hits.iter().filter(|&&b|b).count() as f64/bins as f64}}));
    }
    Ok(out)
}
pub(super) fn run(p: &J, dir: &Path) -> Res<Vec<PathBuf>> {
    let g = grid(path(p, "dem")?)?;
    let cell = geotiff::square_cell(g.cell, 1e-6).map_err(|_| "Square cells required")?;
    let lo = (number(p, "low", 100., 0., 1e8)? / cell).ceil() as usize;
    let hi = (number(p, "high", 300., 0., 1e8)? / cell).floor() as usize;
    let features = detect(&g, lo, hi, number(p, "support", 50., 1., 100.)?)?;
    Ok(vec![geo(dir.join("arcs.geojson"), features, g.epsg())?])
}
#[test]
fn circle_and_plane() {
    let mut g = demo_grid(101, 101, 1.);
    assert!(detect(&g, 23, 28, 60.).unwrap().is_empty());
    for i in 0..g.z.len() {
        g.z[i] = if ((i % 101) as f64 - 50.).hypot((i / 101) as f64 - 50.) < 25. {
            1.
        } else {
            0.
        };
    }
    let rings = detect(&g, 23, 28, 45.).unwrap();
    assert!(
        rings
            .iter()
            .any(|f| (f["properties"]["radius_m"].as_f64().unwrap() - 25.).abs() < 1.)
    );
}
