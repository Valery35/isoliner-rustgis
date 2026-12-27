use super::*;

// Column order after X,Y defines stratigraphic order.
fn measurements(file: &Path) -> Res<(Vec<String>, Vec<Vec<f64>>)> {
    let mut r = csv::Reader::from_path(file).map_err(err)?;
    let names = r
        .headers()
        .map_err(err)?
        .iter()
        .skip(2)
        .map(|s| s.trim().to_owned())
        .collect::<Vec<_>>();
    if names.is_empty() || names.len() > 64 {
        return Err("CSV: x,y,bed1,…,bed64".into());
    }
    let mut seen = std::collections::HashSet::new();
    for name in &names {
        if name.is_empty()
            || name.len() > 80
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
            || !seen.insert(name.to_lowercase())
        {
            return Err(format!("Invalid or duplicate bed name: {name}"));
        }
    }
    let keys = ["x", "y"]
        .into_iter()
        .chain(names.iter().map(String::as_str))
        .collect::<Vec<_>>();
    let rows = csv_rows(file, &keys)?;
    if rows.iter().any(|r| r[2..].iter().any(|&v| v < 0.)) {
        return Err("Negative measured thickness".into());
    }
    Ok((names, rows))
}
fn bounds(rows: &[Vec<f64>], k: usize, sigma: f64) -> (f64, f64) {
    let mean = rows.iter().map(|r| r[k]).sum::<f64>() / rows.len() as f64;
    let sd = (rows.iter().map(|r| (r[k] - mean).powi(2)).sum::<f64>()
        / (rows.len() - 1).max(1) as f64)
        .sqrt();
    ((mean - sigma * sd).max(0.), mean + sigma * sd)
}
fn idw(rows: &[Vec<f64>], k: usize, x: f64, y: f64) -> f64 {
    let (mut sum, mut total) = (0., 0.);
    let (mut exact, mut n) = (0., 0);
    for row in rows {
        let d2 = (row[0] - x).powi(2) + (row[1] - y).powi(2);
        if d2 == 0. {
            exact += row[k];
            n += 1;
        } else {
            sum += row[k] / d2;
            total += 1. / d2;
        }
    }
    if n > 0 { exact / n as f64 } else { sum / total }
}
pub(super) fn run(id: &str, p: &J, dir: &Path) -> Res<Vec<PathBuf>> {
    if id == "beds-example" {
        let g = demo_grid(40, 30, 15.);
        let relief = dir.join("roof.tif");
        let mut z = Vec::new();
        let mut csv = String::from("x,y,A,B,C\n");
        for i in 0..g.z.len() {
            let (u, v) = ((i % 40) as f64, (i / 40) as f64);
            z.push(185. + 8. * (u / 8.).sin() + v / 6.);
            if i % 40 % 5 == 0 && i / 40 % 5 == 0 {
                csv.push_str(&format!(
                    "{},{},{},{},{}\n",
                    500007.5 + u * 15.,
                    6499992.5 - v * 15.,
                    5. + u / 15.,
                    (v - 5.).max(0.) / 4.,
                    8. + (v / 7.).cos()
                ));
            }
        }
        let wells = dir.join("wells.csv");
        fs::write(&wells, csv).map_err(err)?;
        return Ok(vec![raster(relief, &g, &z)?, wells]);
    }
    let (names, rows) = measurements(path(p, "file")?)?;
    let fix = id == "beds-correct";
    let sigma = number(p, "sigma", 2., 0., 20.)?;
    let paths = p["layers"]
        .as_str()
        .unwrap_or("")
        .split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(Path::new)
        .collect::<Vec<_>>();
    if fix && (paths.len() != names.len() * 2 || rows.len() < 2) {
        return Err("Supply a top/bottom pair for every CSV bed and at least two wells".into());
    }
    let g = grid(if fix { paths[0] } else { path(p, "dem")? })?;
    if !fix
        && g.z
            .len()
            .saturating_mul(rows.len())
            .saturating_mul(names.len())
            > 250_000_000
    {
        return Err("Reduce the area or the number of wells".into());
    }
    let (x0, y0) = g.origin();
    if !fix
        && !rows.iter().any(|r| {
            r[0] >= x0
                && r[0] <= x0 + g.cell.0 * g.width as f64
                && r[1] <= y0
                && r[1] >= y0 - g.cell.1 * g.height as f64
        })
    {
        return Err("No wells in grid extent. Check CRS".into());
    }
    let mut top = g.z.clone();
    let mut files = vec![];
    let mut stats = String::from("bed,lower,upper,corrected\n");
    for (k, name) in names.iter().enumerate() {
        let mut bottom = top.clone();
        let limits = bounds(&rows, k + 2, sigma);
        if fix {
            let a = grid(paths[2 * k])?;
            let b = grid(paths[2 * k + 1])?;
            if [&a, &b].iter().any(|s| !s.same_grid(&g) || !s.same_crs(&g)) {
                return Err("Stack grid or CRS mismatch".into());
            }
            let mut changed = 0;
            for (i, z) in bottom.iter_mut().enumerate() {
                if a.mask[i] || b.mask[i] || !top[i].is_finite() || g.mask[i] {
                    *z = f64::NAN;
                    continue;
                }
                let raw = a.z[i] - b.z[i];
                // Preserve pinch-outs. An inverted bed is not a pinch-out.
                let t = if raw == 0. {
                    0.
                } else {
                    raw.clamp(limits.0, limits.1)
                };
                if t != raw {
                    changed += 1
                }
                *z -= t;
            }
            stats.push_str(&format!("{name},{},{},{changed}\n", limits.0, limits.1));
        } else {
            for (i, z) in bottom.iter_mut().enumerate() {
                if g.mask[i] {
                    continue;
                }
                let x = x0 + (0.5 + (i % g.width) as f64) * g.cell.0;
                let y = y0 - (0.5 + (i / g.width) as f64) * g.cell.1;
                *z -= idw(&rows, k + 2, x, y);
            }
        }
        files.push(raster(dir.join(format!("{name}_top.tif")), &g, &top)?);
        files.push(raster(dir.join(format!("{name}_bottom.tif")), &g, &bottom)?);
        top = bottom;
    }
    let list = dir.join("layers.txt");
    fs::write(
        &list,
        files
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join(";"),
    )
    .map_err(err)?;
    files.push(list);
    if fix {
        let f = dir.join("corrections.csv");
        fs::write(&f, stats).map_err(err)?;
        files.push(f);
    }
    Ok(files)
}
#[test]
fn same_location_and_limits() {
    let r = vec![vec![0., 0., 2.], vec![0., 0., 4.], vec![2., 0., 3.]];
    assert_eq!(idw(&r, 2, 0., 0.), 3.);
    assert_eq!(bounds(&r, 2, 1.), (2., 4.));
}
