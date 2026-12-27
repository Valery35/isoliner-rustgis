use super::*;
use crate::{
    krige::{Structure, Variogram, solve},
    npy_rng::Rng,
};

fn centre(g: &Grid, i: usize) -> [f64; 2] {
    let (x, y) = g.origin();
    [
        x + (i % g.width) as f64 * g.cell.0 + g.cell.0 / 2.,
        y - (i / g.width) as f64 * g.cell.1 - g.cell.1 / 2.,
    ]
}
fn pixel(g: &Grid, x: f64, y: f64) -> Res<usize> {
    let (x0, y0) = g.origin();
    let c = ((x - x0) / g.cell.0).floor();
    let r = ((y0 - y) / g.cell.1).floor();
    if !(0. ..g.width as f64).contains(&c) || !(0. ..g.height as f64).contains(&r) {
        return Err("Sample outside grid".into());
    }
    let i = r as usize * g.width + c as usize;
    if g.mask[i] {
        return Err("Sample on NoData".into());
    }
    Ok(i)
}
fn example(dir: &Path, seed: u128) -> Res<Vec<PathBuf>> {
    let g = demo_grid(50, 40, 20.);
    let mut rng = Rng::new(seed);
    let mut field = vec![];
    let mut truth = vec![];
    let mut points = vec![];
    for i in 0..g.z.len() {
        let [x, y] = centre(&g, i);
        let a = (x - 500000.) / 100.;
        let b = (6500000. - y) / 100.;
        let drift = a * 1.3 + b.cos() * 2.;
        let z = 10. + drift * 1.5 + 2. * (a + b).sin();
        field.push(drift);
        truth.push(z);
    }
    for i in rng.choice(g.z.len(), 80).ok_or("Example sample size")? {
        let z = truth[i];
        let class = if z < 17. {
            1
        } else if z < 24. {
            2
        } else {
            3
        };
        points.push(json!({"type":"Feature","geometry":{"type":"Point","coordinates":centre(&g,i)},"properties":{"value":z,"class":class,"mass":1.,"prec":30.}}));
    }
    Ok(vec![
        geo(dir.join("samples.geojson"), points, g.epsg())?,
        raster(dir.join("drift.tif"), &g, &field)?,
        raster(dir.join("truth.tif"), &g, &truth)?,
    ])
}

#[derive(Clone, Copy)]
struct Sample {
    xy: [f64; 2],
    value: f64,
    drift: f64,
}
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
// Simple kriging, optionally augmented by unbiasedness and external drift.
fn weights(
    samples: &[Sample],
    point: [f64; 2],
    drift: Option<f64>,
    vg: &Variogram,
) -> Option<(Vec<f64>, f64)> {
    let n = samples.len();
    if n == 0 {
        return Some((vec![], 1.));
    }
    if let Some(i) = samples.iter().position(|v| v.xy == point) {
        let mut w = vec![0.; n];
        w[i] = 1.;
        return Some((w, 0.));
    }
    let base = samples[0].drift;
    let span = samples
        .iter()
        .map(|s| (s.drift - base).abs())
        .fold(0., f64::max);
    let constraints = if let Some(v) = drift {
        if span > 1e-10 {
            2
        } else if (v - base).abs() <= 1e-10 {
            1
        } else {
            return None;
        }
    } else {
        0
    };
    let mut m = vec![vec![0.; n + constraints]; n + constraints];
    let mut rhs = vec![0.; m.len()];
    let cov = |a: [f64; 2], b: [f64; 2]| vg.cova(a[0] - b[0], a[1] - b[1]);
    for (i, s) in samples.iter().enumerate() {
        for j in 0..=i {
            let v = cov(s.xy, samples[j].xy);
            m[i][j] = v;
            m[j][i] = v;
        }
        rhs[i] = cov(s.xy, point);
        if constraints > 0 {
            m[i][n] = 1.;
            m[n][i] = 1.;
            rhs[n] = 1.;
        }
        if constraints == 2 {
            let u = (s.drift - base) / span;
            m[i][n + 1] = u;
            m[n + 1][i] = u;
            rhs[n + 1] = (drift? - base) / span;
        }
    }
    let mut w = solve(m, rhs.clone())?;
    let var = vg.maxcov - w.iter().zip(&rhs).map(|(a, b)| a * b).sum::<f64>();
    w.truncate(n);
    Some((w, var.max(0.)))
}
fn normal_score(p: f64) -> f64 {
    let (mut lo, mut hi) = (-8., 8.);
    for _ in 0..48 {
        let mid = (lo + hi) / 2.;
        if crate::raster_cmd::normal_cdf(mid) < p {
            lo = mid
        } else {
            hi = mid
        }
    }
    (lo + hi) / 2.
}
fn score_table(points: &[Sample]) -> Vec<(f64, f64)> {
    let mut values = points.iter().map(|s| s.value).collect::<Vec<_>>();
    values.sort_by(f64::total_cmp);
    let mut scores = vec![];
    let mut rank = 0;
    for group in values.chunk_by(|x, y| x == y) {
        let p = (rank as f64 + 0.5 * group.len() as f64) / values.len() as f64;
        scores.push((normal_score(p), group[0]));
        rank += group.len();
    }
    scores
}
fn simulate(
    g: &Grid,
    points: &[Sample],
    vg: &Variogram,
    neighbours: usize,
    rng: &mut Rng,
) -> Res<Vec<f64>> {
    let table = score_table(points);
    let mut data = vec![f64::NAN; g.z.len()];
    for s in points {
        let i = pixel(g, s.xy[0], s.xy[1])?;
        if data[i].is_finite() {
            return Err("More than one hard sample per cell".into());
        }
        data[i] = table[table.partition_point(|v| v.1 < s.value)].0;
    }
    let mut order = (0..data.len())
        .filter(|&i| !g.mask[i] && data[i].is_nan())
        .collect::<Vec<_>>();
    for i in (1..order.len()).rev() {
        let j = rng.integers(0, (i + 1) as i64) as usize;
        order.swap(i, j);
    }
    let (rx, ry) = (
        (vg.aa[0] / g.cell.0).ceil() as usize,
        (vg.aa[0] / g.cell.1).ceil() as usize,
    );
    if (rx.min(g.width) * 2 + 1)
        .saturating_mul(ry.min(g.height) * 2 + 1)
        .saturating_mul(order.len())
        > 200_000_000
    {
        return Err("Reduce search range or grid size".into());
    }
    for i in order {
        let (r, c) = (i / g.width, i % g.width);
        let pt = centre(g, i);
        let mut local = vec![];
        for row in r.saturating_sub(ry)..=r.saturating_add(ry).min(g.height - 1) {
            for col in c.saturating_sub(rx)..=c.saturating_add(rx).min(g.width - 1) {
                let j = row * g.width + col;
                if data[j].is_nan() {
                    continue;
                }
                let xy = centre(g, j);
                let d = distance(pt, xy);
                if d <= vg.aa[0] {
                    local.push((
                        d,
                        Sample {
                            xy,
                            value: data[j],
                            drift: 0.,
                        },
                    ));
                }
            }
        }
        local.sort_by(|a, b| a.0.total_cmp(&b.0));
        let nearby = local
            .into_iter()
            .take(neighbours)
            .map(|v| v.1)
            .collect::<Vec<_>>();
        let (weights, var) = weights(&nearby, pt, None, vg).ok_or("Singular SGS neighbourhood")?;
        let mean = weights
            .iter()
            .zip(nearby)
            .map(|(w, s)| w * s.value)
            .sum::<f64>();
        data[i] = mean + var.sqrt() * rng.standard_normal();
    }
    for z in &mut data {
        if z.is_finite() {
            *z = crate::section_inter::profile_y_at(&table, *z);
        }
    }
    for s in points {
        data[pixel(g, s.xy[0], s.xy[1])?] = s.value;
    }
    Ok(data)
}
pub(super) fn run(id: &str, p: &J, dir: &Path) -> Res<Vec<PathBuf>> {
    let seed = number(p, "seed", 42., 0., 2147483647.)? as u128;
    if id == "geo-example" {
        return example(dir, seed);
    }
    let g = grid(path(p, "dem")?)?;
    let (features, code) = super::sections::load(path(p, "objects")?)?;
    super::sections::same(code, g.epsg())?;
    let field = p["field"].as_str().unwrap_or("value");
    let mut points = vec![];
    let mut xy_seen = std::collections::BTreeSet::new();
    for f in features {
        let xy = super::sections::xy(&f["geometry"]["coordinates"])?;
        if !xy_seen.insert(xy.map(f64::to_bits)) {
            return Err("Duplicate sample coordinates".into());
        }
        let value = super::sections::height(&f, field)
            .ok_or_else(|| format!("Missing numeric field {field}"))?;
        let drift = g.z[pixel(&g, xy[0], xy[1])?];
        points.push(Sample { xy, value, drift });
    }
    if points.len() < 2 {
        return Err("Need at least two samples".into());
    }
    let range = number(p, "range_m", 200., 0.001, 1e8)?;
    let neighbours = number(p, "neighbours", 12., 2., 32.)? as usize;
    let vg = Variogram::new(
        0.,
        &[Structure {
            it: 1,
            cc: 1.,
            aa: range,
            ang: 0.,
            anis: 1.,
        }],
    );
    let mut files = vec![];
    if id == "geo-sgs" {
        let mut rng = Rng::new(seed);
        let count = number(p, "count", 1., 1., 30.)? as usize;
        if g.z.len().saturating_mul(count) > 2_000_000 {
            return Err("Reduce grid or realisations".into());
        }
        for k in 1..=count {
            files.push(raster(
                dir.join(format!("sgs_{k}.tif")),
                &g,
                &simulate(&g, &points, &vg, neighbours, &mut rng)?,
            )?);
        }
        return Ok(files);
    }
    let indicator = id == "geo-indicator";
    let mut classes = points.iter().map(|s| s.value).collect::<Vec<_>>();
    classes.sort_by(f64::total_cmp);
    classes.dedup();
    if indicator
        && (classes.len() < 2
            || classes.len() > 32
            || classes
                .iter()
                .any(|v| v.fract() != 0. || v.abs() > 16_777_216. || *v == -9999.))
    {
        return Err("Expected 2–32 integer class codes, excluding -9999".into());
    }
    if !indicator {
        classes.clear()
    }
    let priors = classes
        .iter()
        .map(|&v| points.iter().filter(|s| s.value == v).count() as f64 / points.len() as f64)
        .collect::<Vec<_>>();
    if g.z.len().saturating_mul(points.len()) > 100_000_000
        || g.z.len().saturating_mul(classes.len() + 1) > 20_000_000
    {
        return Err("Reduce grid size or samples".into());
    }
    let mut output = vec![f64::NAN; g.z.len()];
    let mut probs = vec![output.clone(); classes.len()];
    for (i, z) in output.iter_mut().enumerate() {
        if g.mask[i] {
            continue;
        }
        let pt = centre(&g, i);
        let mut nearest = points
            .iter()
            .map(|&s| (distance(s.xy, pt), s))
            .collect::<Vec<_>>();
        nearest.sort_by(|a, b| a.0.total_cmp(&b.0));
        let local = nearest
            .into_iter()
            .take(neighbours)
            .map(|a| a.1)
            .collect::<Vec<_>>();
        let Some((w, _)) = weights(&local, pt, (!indicator).then_some(g.z[i]), &vg) else {
            continue;
        };
        if indicator {
            let mut total = 0.;
            for (k, &class) in classes.iter().enumerate() {
                let prior = priors[k];
                let estimate = prior
                    + w.iter()
                        .zip(&local)
                        .map(|(w, s)| w * ((s.value == class) as u8 as f64 - prior))
                        .sum::<f64>();
                probs[k][i] = estimate.clamp(0., 1.);
                total += probs[k][i];
            }
            if total > 0. {
                let mut best = 0;
                for k in 0..classes.len() {
                    probs[k][i] /= total;
                    if probs[k][i] > probs[best][i] {
                        best = k
                    }
                }
                *z = classes[best];
            }
        } else {
            *z = w.iter().zip(&local).map(|(w, s)| w * s.value).sum();
        }
    }
    if !output.iter().any(|v| v.is_finite()) {
        return Err("No solvable neighbourhoods".into());
    }
    files.push(raster(
        dir.join(if indicator {
            "classes.tif"
        } else {
            "estimate.tif"
        }),
        &g,
        &output,
    )?);
    for (v, z) in classes.iter().zip(probs) {
        files.push(raster(dir.join(format!("probability_{v}.tif")), &g, &z)?);
    }
    Ok(files)
}
#[test]
fn external_drift_reproduces_affine_relation() {
    let vg = Variogram::new(
        0.,
        &[Structure {
            it: 1,
            cc: 1.,
            aa: 10.,
            ang: 0.,
            anis: 1.,
        }],
    );
    let samples = [0., 2., 7.].map(|v| Sample {
        xy: [v, 0.],
        value: 2. + 3. * v,
        drift: v,
    });
    let (w, _) = weights(&samples, [4., 1.], Some(4.), &vg).unwrap();
    let estimate = w.iter().zip(samples).map(|(a, s)| a * s.value).sum::<f64>();
    assert!((estimate - 14.).abs() < 1e-8);
}

#[test]
fn example_probabilities_and_conditional_nodes() -> Res<()> {
    let dir = run_dir("geo-test")?;
    let files = example(&dir, 43)?;
    let params = json!({"objects":files[0],"dem":files[1],"field":"class"});
    let maps = run("geo-indicator", &params, &dir)?;
    let outputs = maps
        .iter()
        .map(|path| grid(path))
        .collect::<Res<Vec<_>>>()?;
    assert_eq!(outputs.len(), 4);
    let classes = &outputs[0];
    for i in 0..classes.z.len() {
        let sum = outputs[1..].iter().map(|g| g.z[i]).sum::<f64>();
        assert!((sum - 1.).abs() < 1e-6);
    }
    let simulation = run("geo-sgs", &json!({"objects":files[0],"dem":files[1]}), &dir)?;
    let simulated = grid(&simulation[0])?;
    let (points, _) = super::sections::load(&files[0])?;
    for f in points {
        let [x, y] = super::sections::xy(&f["geometry"]["coordinates"])?;
        let i = pixel(classes, x, y)?;
        assert_eq!(classes.z[i], f["properties"]["class"].as_f64().unwrap());
        assert!((simulated.z[i] - f["properties"]["value"].as_f64().unwrap()).abs() < 1e-5);
    }
    for file in files.iter().chain(&maps).chain(&simulation) {
        fs::remove_file(file).map_err(err)?;
    }
    fs::remove_dir(dir).map_err(err)?;
    Ok(())
}
