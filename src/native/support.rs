use super::sections::{height, load, same, xy};
use super::*;

struct Acc<'a> {
    grid: &'a Grid,
    mass: Vec<f64>,
    spread: Vec<f64>,
    work: usize,
}
impl Acc<'_> {
    fn deposit(&mut self, pt: [f64; 2], sigma: f64, mass: f64) -> Res<()> {
        let g = self.grid;
        let (x0, y0) = g.origin();
        let s = sigma.max(g.cell.0 / 2.);
        let rad = 3. * s;
        let c = ((pt[0] - x0) / g.cell.0) - 0.5;
        let r = ((y0 - pt[1]) / g.cell.1) - 0.5;
        let n = rad / g.cell.0;
        let mut weights = vec![];
        let mut total = 0.;
        for y in (r - n).ceil() as usize..=((r + n).floor() as usize).min(g.height - 1) {
            for x in (c - n).ceil() as usize..=((c + n).floor() as usize).min(g.width - 1) {
                self.work = self.work.checked_sub(1).ok_or("Reduce kernel size")?;
                let i = y * g.width + x;
                if g.mask[i] {
                    continue;
                }
                let d = (x as f64 - c).hypot(y as f64 - r) * g.cell.0;
                if d <= rad {
                    let w = (-0.5 * (d / s).powi(2)).exp();
                    total += w;
                    weights.push((i, w));
                }
            }
        }
        if total == 0. {
            return Err("Kernel outside grid. Check coordinates, extent and CRS".into());
        }
        for (i, w) in weights {
            self.mass[i] += mass * w / total;
            self.spread[i] += mass * w / total * s;
        }
        Ok(())
    }
    fn polygon(&mut self, coords: &J, mass: f64) -> Res<()> {
        let rings = coords
            .as_array()
            .ok_or("Polygon rings required")?
            .iter()
            .map(|r| {
                r.as_array()
                    .ok_or("Invalid ring")?
                    .iter()
                    .map(xy)
                    .collect::<Res<Vec<_>>>()
            })
            .collect::<Res<Vec<_>>>()?;
        if rings.iter().any(|r| r.len() < 4 || r.first() != r.last()) {
            return Err("Unclosed polygon".into());
        }
        let g = self.grid;
        let (x0, y0) = g.origin();
        let mut cells = vec![];
        let edges = rings.iter().map(Vec::len).sum::<usize>();
        self.work = self
            .work
            .checked_sub(g.z.len().saturating_mul(edges))
            .ok_or("Crop grid or simplify polygon")?;
        for i in 0..g.z.len() {
            if g.mask[i] {
                continue;
            }
            let x = x0 + (0.5 + (i % g.width) as f64) * g.cell.0;
            let y = y0 - (0.5 + (i / g.width) as f64) * g.cell.1;
            let mut inside = false;
            for ring in &rings {
                for edge in ring.windows(2) {
                    let [a, b] = edge[0];
                    let [u, v] = edge[1];
                    if (b > y) != (v > y) && x < a + (u - a) * (y - b) / (v - b) {
                        inside = !inside;
                    }
                }
            }
            if inside {
                cells.push(i)
            }
        }
        if cells.is_empty() {
            return Err("No cell centres inside polygon".into());
        }
        let m = mass / cells.len() as f64;
        for i in cells {
            self.mass[i] += m;
        }
        Ok(())
    }
}
pub(super) fn run(p: &J, dir: &Path) -> Res<Vec<PathBuf>> {
    let g = grid(path(p, "dem")?)?;
    let cell = geotiff::square_cell(g.cell, 1e-6).map_err(|_| "Use square cells")?;
    let (features, code) = load(path(p, "objects")?)?;
    same(code, g.epsg())?;
    let mut acc = Acc {
        grid: &g,
        mass: vec![0.; g.z.len()],
        spread: vec![0.; g.z.len()],
        work: 150_000_000,
    };
    let field = p["field"].as_str().unwrap_or("mass");
    let default = number(p, "sigma", 50., 0., 1e8)?;
    let mut sum = 0.;
    for f in features {
        let mass = height(&f, field)
            .filter(|v| *v >= 0.)
            .ok_or("Missing or negative mass")?;
        if mass == 0. {
            continue;
        }
        let c = &f["geometry"]["coordinates"];
        match f["geometry"]["type"].as_str() {
            Some("Point") => acc.deposit(xy(c)?, height(&f, "prec").unwrap_or(default), mass)?,
            Some("LineString") => {
                let pts = c
                    .as_array()
                    .ok_or("Invalid line")?
                    .iter()
                    .map(xy)
                    .collect::<Res<Vec<_>>>()?;
                let sigma = height(&f, "half").unwrap_or(default);
                let start = height(&f, "from_m").unwrap_or(0.).max(0.);
                let end = height(&f, "to_m").unwrap_or(f64::INFINITY);
                let mut s = 0.;
                let mut parts = vec![];
                let mut total = 0.;
                for e in pts.windows(2) {
                    let [x, y] = e[0];
                    let (dx, dy) = (e[1][0] - x, e[1][1] - y);
                    let length = dx.hypot(dy);
                    let a = start.max(s);
                    let b = end.min(s + length);
                    if b > a {
                        let n = ((b - a) / (0.5 * cell)).ceil() as usize;
                        if n > 1_000_000 - parts.len() {
                            return Err("Line too long".into());
                        }
                        for j in 0..n {
                            let t = (a - s + (b - a) * (j as f64 + 0.5) / n as f64) / length;
                            parts.push(([x + t * dx, y + t * dy], (b - a) / n as f64));
                        }
                        total += b - a;
                    }
                    s += length;
                }
                if total == 0. {
                    return Err("Empty line interval".into());
                }
                for (pt, l) in parts {
                    acc.deposit(pt, sigma, mass * l / total)?
                }
            }
            Some("Polygon") => acc.polygon(c, mass)?,
            _ => return Err("Use Point, LineString or Polygon".into()),
        }
        sum += mass;
    }
    if sum == 0. {
        return Err("No positive measurements".into());
    }
    let placed = acc.mass.iter().sum::<f64>();
    if (placed - sum).abs() > 1e-8 * sum {
        return Err("Mass balance failed".into());
    }
    for (s, m) in acc.spread.iter_mut().zip(&mut acc.mass) {
        *s = if *m > 0. { *s / *m } else { f64::NAN };
        *m *= 1e6 / (cell * cell);
    }
    let report = dir.join("balance.csv");
    fs::write(&report, format!("input,placed\n{sum},{placed}\n")).map_err(err)?;
    Ok(vec![
        raster(dir.join("density.tif"), &g, &acc.mass)?,
        raster(dir.join("spread.tif"), &g, &acc.spread)?,
        report,
    ])
}
