//! Surface folding from the local residual variance of a least-squares plane.
type Moments = [f64; 10];

fn reflected_sum(line: &[Moments], window: usize) -> Vec<Moments> {
    let period = (2 * line.len() - 2).max(1);
    let mut prefix = vec![[0.0; 10]; period + 1];
    for i in 0..period {
        let point = line[i.min(period - i)];
        prefix[i + 1] = std::array::from_fn(|k| prefix[i][k] + point[k]);
    }
    (0..line.len())
        .map(|i| {
            let start = (i + period - (window / 2) % period) % period;
            let end = start + window % period;
            std::array::from_fn(|k| {
                let cycles = window / period + end / period;
                cycles as f64 * prefix[period][k] + prefix[end % period][k] - prefix[start][k]
            })
        })
        .collect()
}

pub fn surface(z: &[f64], width: usize, window: usize) -> (Vec<f64>, Vec<f64>) {
    let height = z.len() / width;
    let mut rows = Vec::with_capacity(z.len());
    for (row, cells) in z.chunks_exact(width).enumerate() {
        let points = cells
            .iter()
            .enumerate()
            .map(|(col, &v)| {
                let (x, y) = (col as f64, row as f64);
                if v.is_finite() {
                    [1., x, y, v, x * x, x * y, y * y, x * v, y * v, v * v]
                } else {
                    [0.; 10]
                }
            })
            .collect::<Vec<_>>();
        rows.extend(reflected_sum(&points, window));
    }
    let mut variance = vec![f64::NAN; z.len()];
    let mut residual = variance.clone();
    for col in 0..width {
        let column = (0..height)
            .map(|r| rows[r * width + col])
            .collect::<Vec<_>>();
        for (r, [n, x, y, v, xx, xy, yy, xv, yv, vv]) in
            reflected_sum(&column, window).into_iter().enumerate()
        {
            let idx = r * width + col;
            if !z[idx].is_finite() {
                continue;
            }
            residual[idx] = z[idx] - v / n;
            if n < 4. {
                continue;
            }
            let (xx, xy, yy) = (xx - x * x / n, xy - x * y / n, yy - y * y / n);
            let (xv, yv) = (xv - x * v / n, yv - y * v / n);
            let det = xx * yy - xy * xy;
            let explained = if det.abs() > 1e-9 {
                (xv * (yy * xv - xy * yv) + yv * (xx * yv - xy * xv)) / det
            } else {
                0.
            };
            variance[idx] = ((vv - v * v / n - explained) / n).max(0.);
        }
    }
    (variance, residual)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reflected_plane_with_hole() {
        let mut z = (0..20)
            .map(|i| (i % 5 + 2 * (i / 5)) as f64)
            .collect::<Vec<_>>();
        z[6] = f64::NAN;
        for w in [3, 9, 21] {
            let (var, res) = surface(&z, 5, w);
            assert!(var[6].is_nan() && res[6].is_nan());
            assert!(
                var.iter()
                    .enumerate()
                    .all(|(i, v)| i == 6 || v.abs() < 1e-9)
            );
        }
    }
}
