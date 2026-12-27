use super::*;
use std::collections::VecDeque;
use std::fmt::Write;

struct Section {
    km: f64,
    x: f64,
    y: f64,
    profile: Vec<[f64; 3]>,
}
// Last column is the roughness of the segment starting at this vertex.
fn rating(profile: &[[f64; 3]], level: f64, slope: f64) -> [f64; 4] {
    let (mut area, mut width, mut perimeter, mut q) = (0., 0., 0., 0.);
    let (mut a, mut wet) = (0., 0.);
    for (i, pair) in profile.windows(2).enumerate() {
        let [d, z, n] = pair[0];
        let [d1, z1, next] = pair[1];
        let (h, k) = (level - z, level - z1);
        if h > 0. || k > 0. {
            let fraction = if h >= 0. && k >= 0. {
                1.
            } else {
                h.max(k) / (h - k).abs()
            };
            let dx = (d1 - d) * fraction;
            let da = 0.5 * dx * (h.max(0.) + k.max(0.));
            let length = (d1 - d).hypot(z1 - z) * fraction;
            a += da;
            wet += length;
            area += da;
            width += dx;
            perimeter += length;
        }
        if n != next || i + 2 == profile.len() || k <= 0. {
            if a > 0. && wet > 0. {
                q += a * (a / wet).powf(2. / 3.) * slope.sqrt() / n;
            }
            a = 0.;
            wet = 0.;
        }
    }
    [area, width, perimeter, q]
}
fn curves(p: &J, dir: &Path) -> Res<Vec<PathBuf>> {
    let step = number(p, "step", 0.1, 0.001, 100.)?;
    let slope = number(p, "slope", 0.0004, 1e-10, 1.)?;
    let rows = csv_rows(path(p, "file")?, &["km", "x", "y", "d", "z", "n"])?;
    let mut sections: Vec<Section> = vec![];
    for r in rows {
        if r[5] <= 0. {
            return Err("Manning n must be positive".into());
        }
        if sections.last().is_none_or(|s| s.km != r[0]) {
            if sections.last().is_some_and(|s| s.km >= r[0]) {
                return Err("Sort profiles by increasing km and d".into());
            }
            sections.push(Section {
                km: r[0],
                x: r[1],
                y: r[2],
                profile: vec![],
            });
        }
        let s = sections.last_mut().ok_or("Missing section")?;
        if r[1] != s.x || r[2] != s.y || s.profile.last().is_some_and(|v| v[0] > r[3]) {
            return Err("Use one centre per section and nondecreasing d".into());
        }
        s.profile.push([r[3], r[4], r[5]]);
    }
    let mut csv = String::from("km,x,y,level,area,width,perimeter,q\n");
    let mut budget = 50_000_000usize;
    for s in sections {
        let v = &s.profile;
        if v.len() < 3 {
            return Err("Need at least three profile vertices".into());
        }
        let bottom = v.iter().map(|r| r[1]).fold(f64::INFINITY, f64::min);
        let top = v[0][1].min(v[v.len() - 1][1]);
        if top <= bottom {
            return Err(format!("Open profile at km {}", s.km));
        }
        let count = ((top - bottom) / step).ceil() as usize;
        if count > 100_000 {
            return Err("Increase stage step".into());
        }
        budget = budget
            .checked_sub((count + 1).saturating_mul(v.len()))
            .ok_or("Increase stage step")?;
        for i in 0..=count {
            let h = (bottom + step * i as f64).min(top);
            let [a, w, b, q] = rating(v, h, slope);
            writeln!(csv, "{},{},{},{h},{a},{w},{b},{q}", s.km, s.x, s.y).map_err(err)?;
        }
    }
    let f = dir.join("curves.csv");
    fs::write(&f, csv).map_err(err)?;
    Ok(vec![f])
}
fn stages(rows: &[Vec<f64>], target: f64) -> Res<Vec<[f64; 3]>> {
    let mut points = vec![];
    for rows in rows.chunk_by(|a, b| a[0] == b[0]) {
        if rows.windows(2).any(|p| {
            p[1][3] < p[0][3] || p[1][4] < p[0][4] || p[1][1] != p[0][1] || p[1][2] != p[0][2]
        }) {
            return Err(format!(
                "Non-monotone curve or changing centre at km {}",
                rows[0][0]
            ));
        }
        let pair = rows
            .windows(2)
            .find(|p| p[0][4] <= target && target <= p[1][4] && p[1][4] > p[0][4])
            .ok_or_else(|| format!("Discharge outside curve at km {}", rows[0][0]))?;
        let (a, b) = (&pair[0], &pair[1]);
        let t = (target - a[4]) / (b[4] - a[4]);
        points.push([a[1], a[2], a[3] + t * (b[3] - a[3])]);
    }
    if points.len() < 2 || points.windows(2).any(|p| p[0][..2] == p[1][..2]) {
        return Err("Need at least two distinct section centres".into());
    }
    Ok(points)
}
fn flood(p: &J, dir: &Path) -> Res<Vec<PathBuf>> {
    let g = grid(path(p, "dem")?)?;
    let q = number(p, "discharge", 30., 1e-10, 1e8)?;
    let centres = stages(
        &csv_rows(path(p, "file")?, &["km", "x", "y", "level", "q"])?,
        q,
    )?;
    let (w, h) = (g.width, g.height);
    if g.z.len().saturating_mul(centres.len()) > 100_000_000 {
        return Err("Reduce extent or number of sections".into());
    }
    let (x0, y0) = g.origin();
    let (dx, dy) = g.cell;
    let mut depth = vec![f64::NAN; w * h];
    let mut connected = vec![false; w * h];
    for (i, depth) in depth.iter_mut().enumerate() {
        if g.mask[i] {
            continue;
        }
        let x = x0 + (i % w) as f64 * dx + dx / 2.;
        let y = y0 - (i / w) as f64 * dy - dy / 2.;
        let mut best = f64::INFINITY;
        for (j, pair) in centres.windows(2).enumerate() {
            let [a, b, z] = pair[0];
            let [c, d, z1] = pair[1];
            let (u, v) = (c - a, d - b);
            let t = ((x - a) * u + (y - b) * v) / (u * u + v * v);
            let t0 = t.clamp(0., 1.);
            let dist = (x - a - u * t0).hypot(y - b - v * t0);
            if dist < best {
                best = dist;
                *depth = if j == 0 && t < 0. || j + 2 == centres.len() && t > 1. {
                    f64::NAN
                } else {
                    (z + t0 * (z1 - z) - g.z[i]).max(0.)
                };
            }
        }
    }
    let mut queue = VecDeque::new();
    for &[x, y, _] in &centres {
        let col = ((x - x0) / dx).floor();
        let row = ((y0 - y) / dy).floor();
        if col >= 0. && row >= 0. && col < w as f64 && row < h as f64 {
            let i = row as usize * w + col as usize;
            if depth[i] > 0. {
                queue.push_back(i);
                connected[i] = true;
            }
        }
    }
    if queue.is_empty() {
        return Err("No wet centre in DEM. Check CRS and discharge".into());
    }
    while let Some(i) = queue.pop_front() {
        for j in [
            i.checked_sub(w),
            i.checked_add(w).filter(|&j| j < w * h),
            i.checked_sub(1).filter(|_| i % w > 0),
            (i % w + 1 < w).then_some(i + 1),
        ]
        .into_iter()
        .flatten()
        {
            if !connected[j] && depth[j] > 0. {
                connected[j] = true;
                queue.push_back(j);
            }
        }
    }
    let mut polygons = vec![];
    for r in 0..h {
        let mut c = 0;
        while c < w {
            if !connected[r * w + c] {
                if depth[r * w + c] > 0. {
                    depth[r * w + c] = 0.;
                }
                c += 1;
                continue;
            }
            let start = c;
            while c < w && connected[r * w + c] {
                c += 1;
            }
            let a = x0 + start as f64 * dx;
            let b = x0 + c as f64 * dx;
            let y = y0 - r as f64 * dy;
            polygons.push(json!({"type":"Feature","properties":{"q":q,"area_m2":(b-a)*dy},"geometry":{"type":"Polygon","coordinates":[[[a,y],[a,y-dy],[b,y-dy],[b,y],[a,y]]]}}));
            if polygons.len() > 300000 {
                return Err("Reduce flood extent".into());
            }
        }
    }
    Ok(vec![
        raster(dir.join("depth.tif"), &g, &depth)?,
        geo(dir.join("flood.geojson"), polygons, g.epsg())?,
    ])
}
fn demo(dir: &Path) -> Res<Vec<PathBuf>> {
    let g = demo_grid(45, 601, 5.);
    let (x0, y0) = g.origin();
    let mut csv = String::from("km,x,y,d,z,n\n");
    for i in 0..4 {
        for (d, z, n) in [
            (0, 101.5, 0.07),
            (60, 100., 0.03),
            (60, 97.5, 0.03),
            (80, 97.5, 0.03),
            (80, 100., 0.07),
            (140, 101.5, 0.07),
        ] {
            writeln!(
                csv,
                "{},{},{},{d},{},{n}",
                10 + i,
                x0 + 112.5,
                y0 - 2.5 - i as f64 * 1000.,
                z - 0.4 * i as f64
            )
            .map_err(err)?;
        }
    }
    let z = (0..g.z.len())
        .map(|i| {
            let dist = ((i % 45) as f64 - 22.).abs() * 5.;
            (if dist <= 10. {
                97.5
            } else {
                100. + (dist - 10.) * 0.025
            }) - (i / 45) as f64 * 0.002
        })
        .collect::<Vec<_>>();
    let file = dir.join("sections.csv");
    fs::write(&file, csv).map_err(err)?;
    Ok(vec![file, raster(dir.join("valley.tif"), &g, &z)?])
}
pub(super) fn run(id: &str, p: &J, dir: &Path) -> Res<Vec<PathBuf>> {
    match id {
        "river-rating" => curves(p, dir),
        "river-flood" => flood(p, dir),
        _ => demo(dir),
    }
}
#[test]
fn rectangular_channel() {
    let [a, w, l, q] = rating(
        &[
            [0., 3., 0.03],
            [0., 0., 0.03],
            [20., 0., 0.03],
            [20., 3., 0.03],
        ],
        2.,
        0.0004,
    );
    assert_eq!([a, w, l], [40., 20., 24.]);
    assert!((q - 40. * (40f64 / 24.).powf(2. / 3.) * 0.02 / 0.03).abs() < 1e-9);
}
#[test]
fn interpolates_only_within_curve() {
    let r = vec![
        vec![1., 0., 0., 10., 0.],
        vec![1., 0., 0., 11., 10.],
        vec![2., 1., 0., 9., 0.],
        vec![2., 1., 0., 10., 10.],
    ];
    assert_eq!(stages(&r, 5.).unwrap()[0][2], 10.5);
    assert!(stages(&r, 11.).is_err());
}
