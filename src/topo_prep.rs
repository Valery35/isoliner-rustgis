// Isoliner для RustGIS.
// Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
// SPDX-License-Identifier: Apache-2.0

//! 2.04 Подготовка рельефа: заполнение понижений и сглаживание.
//! Порт `topo_smooth.py` модуля QGIS.

/// FPDEMS для 2.01. NoData участвует только как заполнение при оценке производных.
pub(crate) fn fpdems(
    grid: &crate::geotiff::Grid,
    filter: usize,
    angle: f64,
    steps: usize,
) -> Vec<f64> {
    let (rows, cols) = (grid.height, grid.width);
    let valid_count = grid.mask.iter().filter(|&&m| !m).count();
    if valid_count == 0 || rows < 2 || cols < 2 {
        return grid.z.clone();
    }
    let mean = grid
        .z
        .iter()
        .zip(&grid.mask)
        .filter_map(|(&z, &m)| (!m).then_some(z))
        .sum::<f64>()
        / valid_count as f64;
    let mut z: Vec<_> = grid
        .z
        .iter()
        .zip(&grid.mask)
        .map(|(&z, &m)| if m { mean } else { z })
        .collect();
    let cell = grid.cell.0;
    let at = |r: usize, c: usize, dr: isize, dc: isize| {
        r.saturating_add_signed(dr).min(rows - 1) * cols + c.saturating_add_signed(dc).min(cols - 1)
    };
    let unit = |v: [f64; 3]| {
        let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
        v.map(|x| x / length)
    };
    let mut next = z.clone();
    let mut normals = vec![[0.0; 3]; z.len()];
    let mut filtered = normals.clone();
    let threshold = angle.to_radians().cos();
    for _ in 0..steps {
        for (i, n) in normals.iter_mut().enumerate() {
            let (r, c) = (i / cols, i % cols);
            let dx = (z[at(r, c, 0, 1)] - z[at(r, c, 0, -1)])
                / (if c == 0 || c + 1 == cols {
                    cell
                } else {
                    2.0 * cell
                });
            let dy = (z[at(r, c, -1, 0)] - z[at(r, c, 1, 0)])
                / (if r == 0 || r + 1 == rows {
                    cell
                } else {
                    2.0 * cell
                });
            *n = unit([-dx.clamp(-10.0, 10.0), -dy.clamp(-10.0, 10.0), 1.0]);
        }
        for axis in [(1, 0), (0, 1)].into_iter().cycle().take(10) {
            for (i, output) in filtered.iter_mut().enumerate() {
                let center = normals[i];
                let mut sum = if grid.mask[i] { [0.0; 3] } else { center };
                let mut count = usize::from(!grid.mask[i]);
                for d in 1..=filter as isize / 2 {
                    for d in [d, -d] {
                        let j = at(i / cols, i % cols, d * axis.0, d * axis.1);
                        let n = normals[j];
                        let dot = center[0] * n[0] + center[1] * n[1] + center[2] * n[2];
                        if !grid.mask[j] && dot >= threshold {
                            for k in 0..3 {
                                sum[k] += n[k];
                            }
                            count += 1;
                        }
                    }
                }
                *output = if count == 0 {
                    unit(center)
                } else {
                    unit(sum.map(|x| x / count as f64))
                };
            }
            std::mem::swap(&mut normals, &mut filtered);
        }
        let slopes: Vec<_> = normals
            .iter()
            .map(|n| {
                let nz = if n[2] > 0.15 { n[2] } else { 0.15 + 1e-9 };
                [
                    (-n[0] / nz).clamp(-10.0, 10.0),
                    (-n[1] / nz).clamp(-10.0, 10.0),
                ]
            })
            .collect();
        for (i, output) in next.iter_mut().enumerate() {
            if grid.mask[i] {
                continue;
            }
            let mut sum = 0.0;
            let mut count = 0;
            for (dr, dc) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                let j = at(i / cols, i % cols, dr, dc);
                if grid.mask[j] {
                    continue;
                }
                let dx = -dc as f64 * cell;
                let dy = dr as f64 * cell;
                let step = dx * 0.5 * (slopes[i][0] + slopes[j][0])
                    + dy * 0.5 * (slopes[i][1] + slopes[j][1]);
                sum += z[j] + step;
                count += 1;
            }
            *output = if count == 0 {
                z[i]
            } else {
                z[i] + 0.5 * (sum / count as f64 - z[i])
            };
        }
        std::mem::swap(&mut z, &mut next);
    }
    for (i, value) in z.iter_mut().enumerate() {
        if grid.mask[i] {
            *value = grid.z[i];
        }
    }
    z
}

/// Направленные проходы Планшона–Дарбу, в том же порядке, что у QGIS.
pub(crate) fn fill_with_slope(
    z: &mut [f64],
    mask: &[bool],
    rows: usize,
    cols: usize,
    eps: f64,
) -> bool {
    const HIGH: f64 = 1e30;
    let original = z.to_vec();
    let mut interior = vec![false; z.len()];
    for r in 1..rows.saturating_sub(1) {
        for c in 1..cols.saturating_sub(1) {
            let i = r * cols + c;
            interior[i] = (r - 1..=r + 1).all(|y| (c - 1..=c + 1).all(|x| !mask[y * cols + x]));
            if interior[i] {
                z[i] = HIGH;
            }
        }
    }
    for _ in 0..100 {
        let mut changed = false;
        for (lines, width, stride, across) in [(rows, cols, cols, 1), (cols, rows, 1, cols)] {
            for reverse in [false, true] {
                for offset in 1..lines {
                    let (line, prev) = if reverse {
                        (lines - 1 - offset, lines - offset)
                    } else {
                        (offset, offset - 1)
                    };
                    for j in 0..width {
                        let i = line * stride + j * across;
                        if !interior[i] {
                            continue;
                        }
                        let neighbor = |x: usize| z[prev * stride + x * across];
                        let candidate = neighbor(j)
                            .min(neighbor(j.saturating_sub(1)))
                            .min(neighbor((j + 1).min(width - 1)))
                            + eps;
                        let value = z[i].min(candidate).max(original[i]);
                        changed |= value != z[i];
                        z[i] = value;
                    }
                }
            }
        }
        if !changed {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod dem_preparation_tests {
    use super::*;

    #[test]
    fn fpdems_matches_qgis_with_missing_cell() {
        let mut grid = crate::geotiff::Grid::from_geotransform(5, 5, 0.0, 0.0, 10.0);
        grid.z = vec![
            20., 19., 18., 17., 16., 21., 12., 11., 15., 16., 22., 10., 5., 14., 17., 23., -9999.,
            7., 13., 18., 24., 23., 22., 21., 20.,
        ];
        grid.mask = grid.z.iter().map(|&z| z == -9999.).collect();
        let expected = [
            19.50638223,
            17.22268227,
            16.23340244,
            16.27258138,
            16.16080209,
            18.60951909,
            12.81254467,
            11.03987844,
            14.31226844,
            15.94460516,
            19.19355053,
            10.65282123,
            6.97565269,
            12.94261334,
            16.36256301,
            21.17891616,
            -9999.,
            10.25359260,
            13.39713138,
            16.95161345,
            23.11970059,
            20.46409287,
            18.61242714,
            18.33668490,
            19.24334127,
        ];
        for (actual, expected) in fpdems(&grid, 5, 15.0, 2).into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-8, "{actual} != {expected}");
        }
    }

    #[test]
    fn depression_filling_leaves_nodata_outlets_and_adds_slope() {
        let mut z = vec![10.0; 49];
        z[3 * 7 + 3] = 0.0;
        z[1 * 7 + 1] = -9999.0;
        let mask: Vec<_> = z.iter().map(|&v| v == -9999.0).collect();
        assert!(fill_with_slope(&mut z, &mask, 7, 7, 0.1));
        assert_eq!(z[8], -9999.0);
        assert_eq!(z[2 * 7 + 2], 10.0);
        assert!((z[3 * 7 + 3] - 10.1).abs() < 1e-10);
    }
}

/// Заполнение понижений (priority-flood).
/// Каждая ячейка приподнимается до минимального уровня, при котором
/// из неё есть путь стока к краю растра.
pub fn fill_depressions(z: &mut [f64], rows: usize, cols: usize, nodata: f64) {
    let n = rows * cols;
    if n == 0 {
        return;
    }

    // Приоритетная очередь (бинарная куча): (высота, индекс).
    let mut visited = vec![false; n];
    let mut heap: Vec<(f64, usize)> = Vec::with_capacity(n);

    // Край заливается первым.
    for r in 0..rows {
        for c in 0..cols {
            if r == 0 || r == rows - 1 || c == 0 || c == cols - 1 {
                let k = r * cols + c;
                if z[k] != nodata && z[k].is_finite() {
                    heap.push((z[k], k));
                    visited[k] = true;
                }
            }
        }
    }
    heap.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    const OFF: [(isize, isize); 8] = [
        (-1, -1),
        (-1, 0),
        (-1, 1),
        (0, -1),
        (0, 1),
        (1, -1),
        (1, 0),
        (1, 1),
    ];

    while let Some((zh, k)) = heap_pop(&mut heap) {
        let r = k / cols;
        let c = k % cols;
        for &(dr, dc) in OFF.iter() {
            let nr = r as isize + dr;
            let nc = c as isize + dc;
            if nr < 0 || nr >= rows as isize || nc < 0 || nc >= cols as isize {
                continue;
            }
            let nk = nr as usize * cols + nc as usize;
            if visited[nk] || z[nk] == nodata || !z[nk].is_finite() {
                continue;
            }
            visited[nk] = true;
            // Ячейка приподнимается до уровня соседа, если она ниже.
            if z[nk] < zh {
                z[nk] = zh;
            }
            heap_push(&mut heap, (z[nk], nk));
        }
    }
}

/// Сглаживание с ограничением: гаусс с обрезкой выбросов.
/// sigma — радиус в ячейках, max_change — предел изменения высоты.
pub fn smooth_clamped(
    z: &[f64],
    rows: usize,
    cols: usize,
    nodata: f64,
    sigma: f64,
    max_change: f64,
) -> Vec<f64> {
    let n = rows * cols;
    let mut out = z.to_vec();
    if sigma <= 0.0 || n == 0 {
        return out;
    }

    let radius = (sigma * 2.0).ceil() as usize;
    // Гауссовы веса.
    let mut gw: Vec<Vec<f64>> = Vec::with_capacity(2 * radius + 1);
    for dr in -(radius as isize)..=(radius as isize) {
        let mut row = Vec::with_capacity(2 * radius + 1);
        for dc in -(radius as isize)..=(radius as isize) {
            let d = ((dr * dr + dc * dc) as f64).sqrt();
            row.push((-(d * d) / (2.0 * sigma * sigma)).exp());
        }
        gw.push(row);
    }

    for r in 0..rows {
        for c in 0..cols {
            let k = r * cols + c;
            if z[k] == nodata || !z[k].is_finite() {
                continue;
            }
            let mut sum = 0.0;
            let mut wsum = 0.0;
            for dr in -(radius as isize)..=(radius as isize) {
                for dc in -(radius as isize)..=(radius as isize) {
                    let nr = r as isize + dr;
                    let nc = c as isize + dc;
                    if nr < 0 || nr >= rows as isize || nc < 0 || nc >= cols as isize {
                        continue;
                    }
                    let nk = nr as usize * cols + nc as usize;
                    if z[nk] == nodata || !z[nk].is_finite() {
                        continue;
                    }
                    let w = gw[(dr + radius as isize) as usize][(dc + radius as isize) as usize];
                    sum += w * z[nk];
                    wsum += w;
                }
            }
            if wsum > 0.0 {
                let smooth = sum / wsum;
                let change = smooth - z[k];
                // Ограничение: изменение не больше max_change.
                let clamped = if change.abs() > max_change {
                    z[k] + max_change * change.signum()
                } else {
                    smooth
                };
                out[k] = clamped;
            }
        }
    }
    out
}

/// Снятие ступеней с ограничением, порт `topo_smooth.smooth_clamped`:
/// 4-соседнее сглаживание, каждая ячейка не уходит от исходной дальше
/// `band` долей сечения. Ограничение держится по исходной поверхности на
/// всех итерациях, поэтому горизонтали не сдвигаются.
pub fn smooth_clamped_terrace(
    z: &[f64],
    rows: usize,
    cols: usize,
    nodata: f64,
    interval: f64,
    iters: usize,
    band: f64,
) -> Vec<f64> {
    let n = rows * cols;
    if n == 0 || iters == 0 || interval <= 0.0 {
        return z.to_vec();
    }
    let valid: Vec<bool> = z.iter().map(|&v| v.is_finite() && v != nodata).collect();
    if !valid.iter().any(|&b| b) {
        return z.to_vec();
    }
    // Центрирование: отметки вокруг среднего, чтобы float32 не терял точность.
    let (sum, cnt) = z
        .iter()
        .zip(&valid)
        .filter(|&(_, &b)| b)
        .fold((0.0f64, 0usize), |(s, c), (&v, _)| (s + v, c + 1));
    let off = sum / cnt as f64;
    let z0: Vec<f64> = z
        .iter()
        .zip(&valid)
        .map(|(&v, &b)| if b { v - off } else { 0.0 })
        .collect();
    let delta = band * interval;
    let lo: Vec<f64> = z0.iter().map(|&v| v - delta).collect();
    let hi: Vec<f64> = z0.iter().map(|&v| v + delta).collect();
    let mut cur = z0.clone();
    let mut next = cur.clone();
    const OFF: [(isize, isize); 4] = [(-1, 0), (0, -1), (0, 1), (1, 0)];
    for _ in 0..iters {
        for r in 0..rows {
            for c in 0..cols {
                let k = r * cols + c;
                if !valid[k] {
                    next[k] = 0.0;
                    continue;
                }
                let mut acc = 4.0 * cur[k];
                let mut w = 4.0;
                for &(dr, dc) in &OFF {
                    let nr = r as isize + dr;
                    let nc = c as isize + dc;
                    if nr < 0 || nr >= rows as isize || nc < 0 || nc >= cols as isize {
                        continue;
                    }
                    let nk = nr as usize * cols + nc as usize;
                    if valid[nk] {
                        acc += cur[nk];
                        w += 1.0;
                    }
                }
                next[k] = (acc / w).clamp(lo[k], hi[k]);
            }
        }
        std::mem::swap(&mut cur, &mut next);
    }
    z.iter()
        .zip(&valid)
        .zip(&cur)
        .map(|((&orig, &b), &v)| if b { v + off } else { orig })
        .collect()
}

/// Извлечение минимального элемента из кучи.
fn heap_pop(heap: &mut Vec<(f64, usize)>) -> Option<(f64, usize)> {
    if heap.is_empty() {
        return None;
    }
    let top = heap[0];
    let last = heap.pop()?;
    if !heap.is_empty() {
        heap[0] = last;
        sift_down(heap, 0);
    }
    Some(top)
}

/// Добавление элемента в кучу. Куча минимальная: priority-flood берёт
/// самую низкую ячейку первой.
fn heap_push(heap: &mut Vec<(f64, usize)>, item: (f64, usize)) {
    heap.push(item);
    let mut i = heap.len() - 1;
    while i > 0 {
        let parent = (i - 1) / 2;
        if heap[i].0 >= heap[parent].0 {
            break;
        }
        heap.swap(i, parent);
        i = parent;
    }
}

/// Просеивание вниз: наверх поднимается меньший из детей.
fn sift_down(heap: &mut [(f64, usize)], start: usize) {
    let n = heap.len();
    let mut i = start;
    loop {
        let left = 2 * i + 1;
        let right = 2 * i + 2;
        let mut best = i;
        if left < n && heap[left].0 < heap[best].0 {
            best = left;
        }
        if right < n && heap[right].0 < heap[best].0 {
            best = right;
        }
        if best == i {
            break;
        }
        heap.swap(i, best);
        i = best;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Котловина заполняется до уровня стока.
    #[test]
    fn fill_pit() {
        let rows = 7;
        let cols = 7;
        let mut z = vec![10.0f64; rows * cols];
        // Котловина в центре.
        z[3 * cols + 3] = 0.0;
        fill_depressions(&mut z, rows, cols, -9999.0);
        // Центр приподнят до уровня соседей.
        assert!(z[3 * cols + 3] >= 9.0, "pit filled to {}", z[3 * cols + 3]);
    }

    /// Снятие ступеней: выброс уменьшается, но не выходит за половину сечения.
    #[test]
    fn terrace_smooth_stays_within_band() {
        let rows = 5;
        let cols = 5;
        let mut z = vec![10.0f64; rows * cols];
        z[12] = 20.0;
        let out = smooth_clamped_terrace(&z, rows, cols, -9999.0, 4.0, 10, 0.5);
        assert!(out[12] < 20.0, "spike stayed {}", out[12]);
        assert!(out[12] >= 18.0 - 1e-9, "spike dropped to {}", out[12]);
        // Ограничение держится для всех ячеек: не дальше половины сечения
        // от собственного исходного значения.
        for (i, &v) in out.iter().enumerate() {
            assert!(
                (v - z[i]).abs() <= 2.0 + 1e-9,
                "cell {i} left the band: {v} vs {}",
                z[i]
            );
        }
    }

    /// Сглаживание: выброс уменьшается.
    #[test]
    fn smooth_outlier() {
        let rows = 5;
        let cols = 5;
        let z = vec![10.0f64; rows * cols];
        // Один выброс.
        let mut z2 = z.clone();
        z2[2 * cols + 2] = 100.0;
        let s = smooth_clamped(&z2, rows, cols, -9999.0, 1.0, 5.0);
        // Выброс уменьшился, но не более чем на max_change.
        assert!(
            s[2 * cols + 2] < 100.0 && s[2 * cols + 2] > 90.0,
            "smoothed={}",
            s[2 * cols + 2]
        );
    }
}
