// Isoliner для RustGIS.
// Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
// SPDX-License-Identifier: Apache-2.0

//! Размерность линии методом циркуля Ричардсона, часть
//! `grid_isolines/fractal.py` модуля (`divider_dimension`).

use crate::numpy;

/// Длина ломаной: длины звеньев складываются как у `np.sum`.
fn polyline_length(p: &[[f64; 2]]) -> f64 {
    let seg: Vec<f64> = p
        .windows(2)
        .map(|w| {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            (dx * dx + dy * dy).sqrt()
        })
        .collect();
    numpy::sum(&seg)
}

/// Число шагов циркуля раствора `r` вдоль ломаной (`_divider_steps`).
fn divider_steps(p: &[[f64; 2]], r: f64) -> usize {
    if p.len() < 2 || r <= 0.0 {
        return 0;
    }
    let mut steps = 0;
    let mut cur = p[0];
    let mut i = 0;
    loop {
        // первая точка ломаной на расстоянии r от cur
        let mut j = i;
        let mut found = false;
        while j < p.len() - 1 {
            let a = if j > i { p[j] } else { cur };
            let b = p[j + 1];
            let da = [a[0] - cur[0], a[1] - cur[1]];
            let db = [b[0] - a[0], b[1] - a[1]];
            let aa = db[0] * db[0] + db[1] * db[1];
            let bb = 2.0 * (da[0] * db[0] + da[1] * db[1]);
            let cc = (da[0] * da[0] + da[1] * da[1]) - r * r;
            if aa > 0.0 {
                let disc = bb * bb - 4.0 * aa * cc;
                if disc >= 0.0 {
                    let tt = (-bb + disc.sqrt()) / (2.0 * aa);
                    if (0.0..=1.0).contains(&tt) {
                        cur = [a[0] + tt * db[0], a[1] + tt * db[1]];
                        steps += 1;
                        i = j;
                        found = true;
                        break;
                    }
                }
            }
            j += 1;
        }
        if !found {
            break;
        }
    }
    steps
}

/// Размерность линии методом циркуля: log N(r) ~ -D log r. Возвращает
/// D (NaN, если раствор не набрал трёх годных точек) и шаги по растворам.
pub fn divider_dimension(p: &[[f64; 2]], n_rulers: usize) -> (f64, Vec<usize>) {
    let l = polyline_length(p);
    if l <= 0.0 {
        return (f64::NAN, Vec::new());
    }
    let rulers: Vec<f64> = numpy::linspace((l / 200.0).ln(), (l / 8.0).ln(), n_rulers)
        .into_iter()
        .map(f64::exp)
        .collect();
    let steps: Vec<usize> = rulers.iter().map(|&r| divider_steps(p, r)).collect();
    let ok: Vec<(f64, usize)> = rulers
        .iter()
        .zip(&steps)
        .filter(|(_, s)| **s >= 2)
        .map(|(r, s)| (*r, *s))
        .collect();
    if ok.len() < 3 {
        return (f64::NAN, steps);
    }
    let x: Vec<f64> = ok.iter().map(|(r, _)| r.ln()).collect();
    let y: Vec<f64> = ok.iter().map(|(_, s)| (*s as f64).ln()).collect();
    let mx = numpy::mean(&x);
    let my = numpy::mean(&y);
    let x: Vec<f64> = x.iter().map(|v| v - mx).collect();
    let num: Vec<f64> = x.iter().zip(&y).map(|(a, b)| a * (b - my)).collect();
    let den: Vec<f64> = x.iter().map(|a| a * a).collect();
    (-(numpy::sum(&num)) / numpy::sum(&den), steps)
}

/// Итог размерности Минковского.
#[derive(Debug, Clone, PartialEq)]
pub struct Minkowski {
    pub d: f64,
    pub r2: f64,
    pub sizes: Vec<f64>,
    pub counts: Vec<usize>,
}

/// Размерность Минковского набора ломаных (`minkowski_dimension`):
/// покрытие ячейками по лесенке размеров от 1/8 диагонали вниз вдвое, для
/// каждой ступени минимум по `offsets` сдвигам сетки (генератор NumPy с
/// зерном `seed`), точки вдоль звеньев с шагом `densify` размера ячейки.
pub fn minkowski_dimension(
    polylines: &[Vec<[f64; 2]>],
    n_sizes: usize,
    offsets: usize,
    densify: f64,
    seed: u128,
) -> Minkowski {
    let segs: Vec<&Vec<[f64; 2]>> = polylines.iter().filter(|p| p.len() >= 2).collect();
    let nan = Minkowski {
        d: f64::NAN,
        r2: f64::NAN,
        sizes: Vec::new(),
        counts: Vec::new(),
    };
    let (mut xmin, mut ymin) = (f64::INFINITY, f64::INFINITY);
    let (mut xmax, mut ymax) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &segs {
        for q in p.iter() {
            xmin = xmin.min(q[0]);
            xmax = xmax.max(q[0]);
            ymin = ymin.min(q[1]);
            ymax = ymax.max(q[1]);
        }
    }
    if segs.is_empty() || ![xmin, xmax, ymin, ymax].iter().all(|v| v.is_finite()) {
        return nan;
    }
    let diag = (xmax - xmin).hypot(ymax - ymin);
    let top = diag / 8.0;
    let sizes: Vec<f64> = (0..n_sizes).map(|k| top / 2f64.powi(k as i32)).collect();
    let mut rng = crate::npy_rng::Rng::new(seed);
    let offs = offsets.max(1);
    let mut counts = Vec::new();
    for &s in &sizes {
        let mut shifts = vec![(0.0, 0.0)];
        for _ in 0..offs - 1 {
            let a = rng.random() * s;
            let b = rng.random() * s;
            shifts.push((a, b));
        }
        let step = (densify > 0.0).then_some(s * densify);
        let mut best: Option<usize> = None;
        for (ox, oy) in shifts {
            let mut cells = std::collections::HashSet::new();
            for p in &segs {
                for w in p.windows(2) {
                    let (x0, y0) = (w[0][0], w[0][1]);
                    let (dx, dy) = (w[1][0] - x0, w[1][1] - y0);
                    let l = (dx * dx + dy * dy).sqrt();
                    let pts: Vec<(f64, f64)> = match step {
                        Some(st) => {
                            let n = ((l / st) as usize).max(1);
                            crate::numpy::linspace(0.0, 1.0, n + 1)
                                .into_iter()
                                .map(|t| (x0 + t * dx, y0 + t * dy))
                                .collect()
                        }
                        None => vec![(x0, y0), (x0 + dx, y0 + dy)],
                    };
                    for (x, y) in pts {
                        let i = ((x - xmin + ox) / s).floor() as i64;
                        let j = ((y - ymin + oy) / s).floor() as i64;
                        cells.insert((i, j));
                    }
                }
            }
            let c = cells.len();
            best = Some(best.map_or(c, |b| b.min(c)));
        }
        counts.push(best.unwrap_or(0));
    }
    let ok: Vec<(f64, usize)> = sizes
        .iter()
        .zip(&counts)
        .filter(|(_, c)| **c > 4)
        .map(|(s, c)| (*s, *c))
        .collect();
    if ok.len() < 3 {
        return Minkowski {
            d: f64::NAN,
            r2: f64::NAN,
            sizes,
            counts,
        };
    }
    let x: Vec<f64> = ok.iter().map(|(s, _)| (1.0 / s).ln()).collect();
    let y: Vec<f64> = ok.iter().map(|(_, c)| (*c as f64).ln()).collect();
    let (mx, my) = (numpy::mean(&x), numpy::mean(&y));
    let xc: Vec<f64> = x.iter().map(|v| v - mx).collect();
    let num: Vec<f64> = xc.iter().zip(&y).map(|(a, b)| a * (b - my)).collect();
    let den: Vec<f64> = xc.iter().map(|a| a * a).collect();
    let d = numpy::sum(&num) / numpy::sum(&den);
    let res: Vec<f64> = y
        .iter()
        .zip(&xc)
        .map(|(b, a)| {
            let e = b - (my + d * a);
            e * e
        })
        .collect();
    let tot: Vec<f64> = y.iter().map(|b| (b - my) * (b - my)).collect();
    let ss_tot = numpy::sum(&tot);
    let r2 = if ss_tot > 0.0 {
        1.0 - numpy::sum(&res) / ss_tot
    } else {
        f64::NAN
    };
    Minkowski {
        d,
        r2,
        sizes,
        counts,
    }
}

/// Сумма в квадратном окне `(2r+1)x(2r+1)` через интегральное изображение
/// (`_boxsum` модуля). У краёв окно урезается, а не сдвигается внутрь.
fn boxsum(a: &[f64], w: usize, h: usize, r: usize) -> Vec<f64> {
    let stride = w + 1;
    let mut p = vec![0.0f64; stride * (h + 1)];
    // np.cumsum(a, axis=0): по столбцам
    for j in 0..w {
        let mut acc = 0.0;
        for i in 0..h {
            acc += a[i * w + j];
            p[(i + 1) * stride + j + 1] = acc;
        }
    }
    // np.cumsum(..., axis=1): по строкам
    for i in 1..=h {
        let mut acc = 0.0;
        for j in 1..=w {
            acc += p[i * stride + j];
            p[i * stride + j] = acc;
        }
    }
    let mut out = vec![0.0f64; w * h];
    for i in 0..h {
        let i0 = i.saturating_sub(r);
        let i1 = (i + r + 1).min(h);
        for j in 0..w {
            let j0 = j.saturating_sub(r);
            let j1 = (j + r + 1).min(w);
            out[i * w + j] = p[i1 * stride + j1] - p[i0 * stride + j1]
                - p[i1 * stride + j0]
                + p[i0 * stride + j0];
        }
    }
    out
}

/// Суммы квадратов разностей и счётчики пар для шага `lag` по X и Y,
/// развёрнутые обратно к форме грида, пара пишется в обе ячейки
/// (`_lag_stats`).
fn lag_stats(z: &[f64], valid: &[bool], w: usize, h: usize, lag: usize) -> (Vec<f64>, Vec<f64>) {
    let n = w * h;
    let (mut s, mut c) = (vec![0.0f64; n], vec![0.0f64; n]);
    let zz: Vec<f64> = z
        .iter()
        .zip(valid)
        .map(|(&v, &ok)| if ok { v } else { 0.0 })
        .collect();
    // X-направление: сперва в правую ячейку, потом в левую - как две
    // векторные операции модуля
    if lag < w {
        for i in 0..h {
            let row = i * w;
            for j in 0..(w - lag) {
                let (hi, lo) = (row + j + lag, row + j);
                if valid[hi] && valid[lo] {
                    let d = zz[hi] - zz[lo];
                    s[hi] += d * d;
                    c[hi] += 1.0;
                }
            }
            for j in 0..(w - lag) {
                let (hi, lo) = (row + j + lag, row + j);
                if valid[hi] && valid[lo] {
                    let d = zz[hi] - zz[lo];
                    s[lo] += d * d;
                    c[lo] += 1.0;
                }
            }
        }
    }
    // Y-направление
    if lag < h {
        for i in 0..(h - lag) {
            for j in 0..w {
                let (hi, lo) = ((i + lag) * w + j, i * w + j);
                if valid[hi] && valid[lo] {
                    let d = zz[hi] - zz[lo];
                    s[hi] += d * d;
                    c[hi] += 1.0;
                }
            }
            for j in 0..w {
                let (hi, lo) = ((i + lag) * w + j, i * w + j);
                if valid[hi] && valid[lo] {
                    let d = zz[hi] - zz[lo];
                    s[lo] += d * d;
                    c[lo] += 1.0;
                }
            }
        }
    }
    (s, c)
}

/// Итог карты размерности: D и H по ячейкам (NaN, где расчёт невозможен).
#[derive(Debug, Clone, PartialEq)]
pub struct FractalMap {
    pub d: Vec<f64>,
    pub h: Vec<f64>,
}

/// Карта фрактальной размерности D в скользящем окне вариограммным
/// методом (`fractal_dimension_map`): наклон лог-лог вариограммы даёт H,
/// D = 3 - H. `mask` - ячейки без данных.
pub fn fractal_dimension_map(
    z: &[f64],
    mask: &[bool],
    w: usize,
    h: usize,
    window: usize,
    max_lag: usize,
    min_pairs: usize,
) -> FractalMap {
    let n = w * h;
    let valid: Vec<bool> = (0..n).map(|i| !mask[i] && z[i].is_finite()).collect();
    let lags: Vec<usize> = (1..=max_lag).collect();
    let logs_h: Vec<f64> = lags.iter().map(|&l| (l as f64).ln()).collect();
    let mean_log = logs_h.iter().sum::<f64>() / logs_h.len() as f64;
    let hx: Vec<f64> = logs_h.iter().map(|v| v - mean_log).collect();
    let denom: f64 = hx.iter().map(|v| v * v).sum();
    let mut ok = vec![true; n];
    let mut lg: Vec<Vec<f64>> = Vec::with_capacity(lags.len());
    for &lag in &lags {
        let (s, c) = lag_stats(z, &valid, w, h, lag);
        let ss = boxsum(&s, w, h, window);
        let nn = boxsum(&c, w, h, window);
        let mut row = vec![0.0f64; n];
        for i in 0..n {
            let g = if nn[i] > 0.0 { 0.5 * ss[i] / nn[i] } else { f64::NAN };
            let good = nn[i] >= min_pairs as f64 && g > 0.0;
            ok[i] &= good;
            if good {
                row[i] = g.ln();
            }
        }
        lg.push(row);
    }
    let mut map = FractalMap {
        d: vec![f64::NAN; n],
        h: vec![f64::NAN; n],
    };
    let nl = lags.len() as f64;
    for i in 0..n {
        let mean = lg.iter().map(|row| row[i]).sum::<f64>() / nl;
        let num: f64 = (0..lags.len()).map(|k| hx[k] * (lg[k][i] - mean)).sum();
        let slope = num / denom;
        let hh = 0.5 * slope;
        let mut d = 3.0 - hh;
        if ok[i] && valid[i] {
            d = d.clamp(2.0, 3.0);
            map.d[i] = d;
            map.h[i] = hh.clamp(0.0, 1.0);
        }
    }
    map
}

/// Глобальные D и H по всему гриду тем же методом
/// (`fractal_dimension_global`).
pub fn fractal_dimension_global(
    z: &[f64],
    mask: &[bool],
    w: usize,
    h: usize,
    max_lag: usize,
) -> (f64, f64) {
    let n = w * h;
    let valid: Vec<bool> = (0..n).map(|i| !mask[i] && z[i].is_finite()).collect();
    let lags: Vec<usize> = (1..=max_lag).collect();
    let mut gs = Vec::with_capacity(lags.len());
    for &lag in &lags {
        let (s, c) = lag_stats(z, &valid, w, h, lag);
        let tot_n: f64 = c.iter().sum();
        if tot_n <= 0.0 {
            return (f64::NAN, f64::NAN);
        }
        let g = 0.5 * s.iter().sum::<f64>() / tot_n;
        if g <= 0.0 {
            return (f64::NAN, f64::NAN);
        }
        gs.push(g.ln());
    }
    let x: Vec<f64> = lags
        .iter()
        .map(|&l| (l as f64).ln())
        .collect::<Vec<f64>>();
    let mx = x.iter().sum::<f64>() / x.len() as f64;
    let my = gs.iter().sum::<f64>() / gs.len() as f64;
    let num: f64 = x
        .iter()
        .zip(&gs)
        .map(|(a, b)| (a - mx) * (b - my))
        .sum();
    let den: f64 = x.iter().map(|a| (a - mx) * (a - mx)).sum();
    let hh = (0.5 * num / den).clamp(0.0, 1.0);
    (3.0 - hh, hh)
}

/// Размерность бинарной маски методом box-counting (`box_count_dimension`):
/// маска покрывается ячейками убывающего размера, наклон log N от
/// log(1/размер) даёт D. Размеры по умолчанию - степени двойки от
/// `min(сторона)//8` вниз до 2.
pub fn box_count_dimension(mask: &[bool], w: usize, h: usize) -> (f64, Vec<usize>, Vec<usize>) {
    let small = w.min(h);
    let top = (small / 8).max(2);
    let k = (top as f64).log2().floor() as u32;
    let mut sizes: Vec<usize> = (1..=k).rev().map(|e| 1usize << e).collect();
    sizes.retain(|&s| s > 1 && s <= small);
    let mut counts = Vec::with_capacity(sizes.len());
    for &s in &sizes {
        let ny = (h / s) * s;
        let nx = (w / s) * s;
        let mut c = 0usize;
        for by in 0..ny / s {
            for bx in 0..nx / s {
                let mut any = false;
                for i in by * s..(by + 1) * s {
                    for j in bx * s..(bx + 1) * s {
                        if mask[i * w + j] {
                            any = true;
                            break;
                        }
                    }
                    if any {
                        break;
                    }
                }
                if any {
                    c += 1;
                }
            }
        }
        counts.push(c);
    }
    let ok: Vec<(usize, usize)> = sizes
        .iter()
        .zip(&counts)
        .filter(|(_, c)| **c > 4)
        .map(|(s, c)| (*s, *c))
        .collect();
    if ok.len() < 2 {
        return (f64::NAN, sizes, counts);
    }
    let x: Vec<f64> = ok.iter().map(|(s, _)| (1.0 / *s as f64).ln()).collect();
    let y: Vec<f64> = ok.iter().map(|(_, c)| (*c as f64).ln()).collect();
    let mx = x.iter().sum::<f64>() / x.len() as f64;
    let my = y.iter().sum::<f64>() / y.len() as f64;
    let num: f64 = x.iter().zip(&y).map(|(a, b)| (a - mx) * (b - my)).sum();
    let den: f64 = x.iter().map(|a| (a - mx) * (a - mx)).sum();
    (num / den, sizes, counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Гладкая плоскость: наклон вариограммы 2, значит D около 2.
    #[test]
    fn surface_of_a_plane_is_two() {
        let (w, h) = (40, 40);
        let z: Vec<f64> = (0..w * h)
            .map(|i| 3.0 * (i % w) as f64 + 7.0 * (i / w) as f64)
            .collect();
        let mask = vec![false; w * h];
        let m = fractal_dimension_map(&z, &mask, w, h, 4, 4, 32);
        let i = 20 * w + 20;
        assert!((m.d[i] - 2.0).abs() < 0.05, "{}", m.d[i]);
        assert!((m.h[i] - 1.0).abs() < 0.05, "{}", m.h[i]);
        let (dg, hg) = fractal_dimension_global(&z, &mask, w, h, 4);
        assert!((dg - 2.0).abs() < 0.05, "{dg}");
        assert!((hg - 1.0).abs() < 0.05, "{hg}");
    }

    /// Линия из ячеек даёт размерность около 1.
    #[test]
    fn box_count_of_a_line_is_one() {
        let (w, h) = (64, 64);
        let mut mask = vec![false; w * h];
        for j in 0..w {
            mask[32 * w + j] = true;
        }
        let (d, sizes, counts) = box_count_dimension(&mask, w, h);
        assert_eq!(sizes, [8, 4, 2]);
        assert_eq!(counts, [8, 16, 32]);
        assert!((d - 1.0).abs() < 0.01, "{d}");
    }

    /// Сплошное пятно даёт размерность около 2.
    #[test]
    fn box_count_of_a_spot_is_two() {
        let (w, h) = (64, 64);
        let mask = vec![true; w * h];
        let (d, _, _) = box_count_dimension(&mask, w, h);
        assert!((d - 2.0).abs() < 0.01, "{d}");
    }

    /// Отрезок по Минковскому - около 1.
    #[test]
    fn minkowski_of_a_segment() {
        let m = minkowski_dimension(&[vec![[0.0, 0.0], [1000.0, 300.0]]], 8, 3, 0.5, 0);
        assert!((m.d - 1.0).abs() < 0.1, "{m:?}");
        assert_eq!(m.counts.len(), 8);
    }

    /// Прямая: размерность около 1. Шаги считаются целыми, неполный
    /// последний шаг теряется, отсюда 1.03, у модуля так же.
    #[test]
    fn straight_line_is_one() {
        let p: Vec<[f64; 2]> = (0..=100).map(|i| [f64::from(i), 0.0]).collect();
        let (d, steps) = divider_dimension(&p, 6);
        assert!((d - 1.0).abs() < 0.05, "{d}");
        assert_eq!(steps.len(), 6);
    }
}
