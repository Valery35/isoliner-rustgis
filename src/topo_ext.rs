// Isoliner для RustGIS.
// Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
// SPDX-License-Identifier: Apache-2.0

//! 2.06 Вершины и ямы: локальные экстремумы с фильтром превышения.
//! Порт `topo_surface.py::find_extremes` модуля QGIS.
//!
//! 2.10 Демо-рельеф: детерминированный синтетический грид.
//!
//! 2.24 Снятие мостов с ЦМР: замена ячеек на мостах интерполяцией русла.

/// Вершина или яма.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Extremum {
    Peak,
    Pit,
}

/// Найденный экстремум.
#[derive(Debug, Clone)]
pub struct PeakPit {
    pub kind: Extremum,
    pub row: usize,
    pub col: usize,
    /// Высота.
    pub z: f64,
    /// Превышение над наименьшим соседом в окне.
    pub prominence: f64,
}

/// NumPy leaves the order of tied values up to the installed sorting backend.
/// That order selects the representative of a flat summit in the QGIS provider.
fn reference_order(group: &[&PeakPit], kind: Extremum) -> Option<Vec<usize>> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let root = crate::qgis_bridge::find_qgis().ok()?;
    let python = crate::qgis_bridge::python_home(&root)
        .ok()?
        .join("python.exe");
    let script = "import sys,numpy as n; a=n.frombuffer(sys.stdin.buffer.read(),dtype='<f8'); sys.stdout.buffer.write(n.argsort(a).astype('<u8').tobytes())";
    let mut child = Command::new(python)
        .args(["-I", "-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut bytes = Vec::with_capacity(group.len() * 8);
    for p in group {
        let v = if kind == Extremum::Peak { -p.z } else { p.z };
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    child.stdin.take()?.write_all(&bytes).ok()?;
    let result = child.wait_with_output().ok()?;
    if !result.status.success() || result.stdout.len() != bytes.len() {
        return None;
    }
    result
        .stdout
        .chunks_exact(8)
        .map(|b| {
            let index = u64::from_le_bytes(b.try_into().ok()?) as usize;
            (index < group.len()).then_some(index)
        })
        .collect()
}

/// Sliding minimum and maximum along one axis. Each cell enters each queue once.
fn window_range(
    length: usize,
    radius: usize,
    mut read: impl FnMut(usize) -> (f64, f64),
    mut write: impl FnMut(usize, f64, f64),
) {
    use std::collections::VecDeque;
    let mut lows: VecDeque<(usize, f64)> = VecDeque::new();
    let mut highs: VecDeque<(usize, f64)> = VecDeque::new();
    let mut next = 0;
    for center in 0..length {
        while next < length && next <= center.saturating_add(radius) {
            let (low, high) = read(next);
            while lows.back().is_some_and(|&(_, v)| v >= low) {
                lows.pop_back();
            }
            while highs.back().is_some_and(|&(_, v)| v <= high) {
                highs.pop_back();
            }
            lows.push_back((next, low));
            highs.push_back((next, high));
            next += 1;
        }
        let first = center.saturating_sub(radius);
        while lows.front().is_some_and(|&(i, _)| i < first) {
            lows.pop_front();
        }
        while highs.front().is_some_and(|&(i, _)| i < first) {
            highs.pop_front();
        }
        if let (Some(&(_, low)), Some(&(_, high))) = (lows.front(), highs.front()) {
            write(center, low, high);
        }
    }
}

/// Локальные экстремумы с фильтром превышения.
/// z — растр (rows × cols), nodata — пропуск, window — окно (нечётное),
/// min_prominence — минимальное превышение.
pub fn peaks_pits(
    z: &[f64],
    rows: usize,
    cols: usize,
    nodata: f64,
    window: usize,
    min_prominence: f64,
) -> Vec<PeakPit> {
    let half = (window / 2).min(cols.max(rows));
    let mut horizontal = vec![(0., 0.); z.len()];
    for row in 0..rows {
        window_range(
            cols,
            half,
            |col| {
                let v = z[row * cols + col];
                if v == nodata || !v.is_finite() {
                    (f64::INFINITY, f64::NEG_INFINITY)
                } else {
                    (v, v)
                }
            },
            |col, low, high| horizontal[row * cols + col] = (low, high),
        );
    }
    let mut vertical = vec![(0., 0.); z.len()];
    for col in 0..cols {
        window_range(
            rows,
            half,
            |row| horizontal[row * cols + col],
            |row, low, high| vertical[row * cols + col] = (low, high),
        );
    }
    let mut candidates = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            let value = z[row * cols + col];
            if !value.is_finite() || value == nodata {
                continue;
            }
            let (low, high) = vertical[row * cols + col];
            if high - low < min_prominence {
                continue;
            }
            for (bound, kind) in [(high, Extremum::Peak), (low, Extremum::Pit)] {
                if value == bound {
                    candidates.push(PeakPit {
                        kind,
                        row,
                        col,
                        z: value,
                        prominence: high - low,
                    });
                }
            }
        }
    }
    let mut out = Vec::new();
    for kind in [Extremum::Peak, Extremum::Pit] {
        let mut group: Vec<_> = candidates.iter().filter(|p| p.kind == kind).collect();
        let row_order = group.clone();
        group.sort_by(|a, b| {
            if kind == Extremum::Peak {
                b.z.total_cmp(&a.z)
            } else {
                a.z.total_cmp(&b.z)
            }
        });
        if group.windows(2).any(|p| p[0].z == p[1].z)
            && let Some(order) = reference_order(&row_order, kind)
        {
            group = order.into_iter().map(|i| row_order[i]).collect();
        }
        let mut taken = vec![false; rows * cols];
        for p in group {
            if taken[p.row * cols + p.col] {
                continue;
            }
            out.push(p.clone());
            for r in p.row.saturating_sub(half)..=p.row.saturating_add(half).min(rows - 1) {
                taken[r * cols + p.col.saturating_sub(half)
                    ..=r * cols + p.col.saturating_add(half).min(cols - 1)]
                    .fill(true);
            }
        }
    }
    out.sort_by(|a, b| b.prominence.total_cmp(&a.prominence));
    out
}

/// 2.10 Демо-рельеф: детерминированный синтетический грид.
/// Синусоидальные холмы и долины для проверки инструментов рельефа.
pub fn demo_terrain(rows: usize, cols: usize) -> Vec<f64> {
    let mut z = Vec::with_capacity(rows * cols);
    for r in 0..rows {
        for c in 0..cols {
            let x = c as f64 / cols as f64 * 4.0 * std::f64::consts::PI;
            let y = r as f64 / rows as f64 * 4.0 * std::f64::consts::PI;
            // Два холма и долина.
            let h1 = 50.0 * (x * 0.7).sin() * (y * 0.5).cos();
            let h2 = 30.0 * (x * 1.3 + 1.0).cos() * (y * 0.8).sin();
            z.push(h1 + h2 + 100.0);
        }
    }
    z
}

/// 2.24 Снятие мостов с ЦМР: замена ячеек выше русла интерполяцией.
/// Мост — ячейки, которые выше окрестности и создают искусственную
/// запруду в стоке. Заменяются билинейной интерполяцией соседей.
pub fn remove_bridges(
    z: &mut [f64],
    rows: usize,
    cols: usize,
    nodata: f64,
    threshold: f64,
) -> usize {
    let orig = z.to_vec();
    let mut replaced = 0;

    // Ядро: сравнение с окрестностью 3×3.
    for r in 1..(rows - 1) {
        for c in 1..(cols - 1) {
            let k = r * cols + c;
            if orig[k] == nodata || !orig[k].is_finite() {
                continue;
            }
            // Среднее валидных соседей.
            let mut sum = 0.0;
            let mut cnt = 0;
            for dr in -1isize..=1 {
                for dc in -1isize..=1 {
                    if dr == 0 && dc == 0 {
                        continue;
                    }
                    let nk = (r as isize + dr) as usize * cols + (c as isize + dc) as usize;
                    if orig[nk] != nodata && orig[nk].is_finite() {
                        sum += orig[nk];
                        cnt += 1;
                    }
                }
            }
            if cnt < 4 {
                continue; // мало соседей — не трогаем.
            }
            let mean = sum / cnt as f64;
            // Ячейка значительно выше среднего соседа — мост.
            if orig[k] - mean > threshold {
                z[k] = mean;
                replaced += 1;
            }
        }
    }
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Один холм — одна вершина.
    #[test]
    fn one_peak() {
        let rows = 15;
        let cols = 15;
        let mut z = vec![0.0f64; rows * cols];
        z[7 * cols + 7] = 20.0; // холм
        let pp = peaks_pits(&z, rows, cols, -9999.0, 3, 1.0);
        let peaks = pp.iter().filter(|p| p.kind == Extremum::Peak).count();
        assert!(peaks >= 1, "peaks={}", peaks);
    }

    /// Одна яма.
    #[test]
    fn one_pit() {
        let rows = 15;
        let cols = 15;
        let mut z = vec![10.0f64; rows * cols];
        z[7 * cols + 7] = 0.0; // яма
        let pp = peaks_pits(&z, rows, cols, -9999.0, 3, 1.0);
        let pits = pp.iter().filter(|p| p.kind == Extremum::Pit).count();
        assert!(pits >= 1, "pits={}", pits);
    }

    /// Демо-рельеф: не плоский.
    #[test]
    fn demo_not_flat() {
        let z = demo_terrain(50, 50);
        let mn = z.iter().cloned().fold(f64::INFINITY, f64::min);
        let mx = z.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        assert!(mx > mn, "mx={} mn={}", mx, mn);
    }

    /// Мост снимается.
    #[test]
    fn bridge_removed() {
        let rows = 7;
        let cols = 7;
        let mut z = vec![10.0f64; rows * cols];
        z[3 * cols + 3] = 50.0; // мост
        let n = remove_bridges(&mut z, rows, cols, -9999.0, 5.0);
        assert!(n >= 1, "removed={}", n);
        assert!(z[3 * cols + 3] < 50.0, "bridge={}", z[3 * cols + 3]);
    }
}
