// Isoliner для RustGIS.
// Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
// SPDX-License-Identifier: Apache-2.0

//! Пересчёт растра на другую сетку: среднее по площади и билинейная
//! выборка.
//!
//! Модуль QGIS приводит обе поверхности к сетке результата `gdal.Warp` с
//! `resampleAlg=average` при укрупнении и `bilinear` при измельчении
//! (`dem_merge.resample_rule`). Здесь те же два правила без GDAL:
//!
//! - среднее - взвешенное по площади пересечения ячеек, вес берётся только
//!   по ячейкам с данными, как `GWKAverageResample`;
//! - билинейная - четыре соседние ячейки с нормализацией по весу годных,
//!   край повторяется, как `GWKBilinearResample4Sample`.
//!
//! Ячейки без данных (nodata, NaN) в расчёт не идут. Если годных ячеек в
//! окне нет, результат - NaN.
//!
//! Накопление идёт в `f64`, а результат округляется до `f32`: модуль просит
//! у `gdal.Warp` канал `GDT_Float32` и читает его обратно уже
//! одинарной точностью. Без этого округления медиана невязки по кольцу
//! уезжает в последних разрядах и врезка расходится с модулем не в бит.

use crate::dem_merge::ResampleRule;
use crate::geotiff::Grid;

/// Пересчитать `src` на сетку `dst` (берётся только привязка `dst`).
pub fn resample(src: &Grid, dst: &Grid, rule: ResampleRule) -> Vec<f64> {
    match rule {
        ResampleRule::Average => average(src, dst),
        ResampleRule::Bilinear => bilinear(src, dst),
    }
}

/// Среднее по площади пересечения.
fn average(src: &Grid, dst: &Grid) -> Vec<f64> {
    let n = dst.width * dst.height;
    let mut out = vec![f64::NAN; n];
    let (sx0, sy_top) = src.origin();
    let (dx0, dy_top) = dst.origin();
    let (csx, csy) = src.cell;
    let cd = dst.cell.0;
    if csx <= 0.0 || csy <= 0.0 || cd <= 0.0 {
        return out;
    }
    for r in 0..dst.height {
        let y_hi = dy_top - r as f64 * cd;
        let y_lo = y_hi - cd;
        // Ячейки источника, пересекающиеся с полосой по Y.
        let r0 = ((sy_top - y_hi) / csy).floor() as i64;
        let r1 = ((sy_top - y_lo) / csy).ceil() as i64 - 1;
        for c in 0..dst.width {
            let x_lo = dx0 + c as f64 * cd;
            let x_hi = x_lo + cd;
            let c0 = ((x_lo - sx0) / csx).floor() as i64;
            let c1 = ((x_hi - sx0) / csx).ceil() as i64 - 1;
            let mut sum = 0.0f64;
            let mut area_sum = 0.0f64;
            for sr in r0.max(0)..=r1.min(src.height as i64 - 1) {
                let sy_hi = sy_top - sr as f64 * csy;
                let sy_lo = sy_hi - csy;
                let oh = y_hi.min(sy_hi) - y_lo.max(sy_lo);
                if oh <= 0.0 {
                    continue;
                }
                for sc in c0.max(0)..=c1.min(src.width as i64 - 1) {
                    let sx_lo = sx0 + sc as f64 * csx;
                    let sx_hi = sx_lo + csx;
                    let ow = x_hi.min(sx_hi) - x_lo.max(sx_lo);
                    if ow <= 0.0 {
                        continue;
                    }
                    let k = sr as usize * src.width + sc as usize;
                    if src.mask[k] || !src.z[k].is_finite() {
                        continue;
                    }
                    let area = ow * oh;
                    sum += src.z[k] * area;
                    area_sum += area;
                }
            }
            if area_sum > 0.0 {
                out[r * dst.width + c] = single(sum / area_sum);
            }
        }
    }
    out
}

/// Значение в одинарной точности, как его хранит канал `GDT_Float32`.
fn single(v: f64) -> f64 {
    f64::from(v as f32)
}

/// Билинейная выборка четырёх соседей, как `GWKBilinearResample4Sample`.
///
/// Доля берётся выражением `1.5 - (f - i)`, а не `1 - t`: в последних
/// битах это разные числа, и в местах, где сумма ложится ровно на границу
/// округления до `f32`, разница видна. Соседи за пределами канала
/// отбрасываются, а не подменяются краем: так `gdal.Warp` оставляет
/// полосу неполного веса и делит на неё.
fn bilinear(src: &Grid, dst: &Grid) -> Vec<f64> {
    let n = dst.width * dst.height;
    let mut out = vec![f64::NAN; n];
    let (sx0, sy_top) = src.origin();
    let (dx0, dy_top) = dst.origin();
    let (csx, csy) = src.cell;
    let cd = dst.cell.0;
    if csx <= 0.0 || csy <= 0.0 || cd <= 0.0 || src.width == 0 || src.height == 0 {
        return out;
    }
    let (sw, sh) = (src.width as i64, src.height as i64);
    // Номер ячейки и доля её соседа справа (снизу).
    let frac = |f: f64| {
        let mut i = (f - 0.5).floor() as i64;
        let mut r = 1.5 - (f - i as f64);
        if i == -1 {
            i = 0;
            r = 1.0;
        }
        (i, r)
    };
    for r in 0..dst.height {
        let yc = dy_top - (r as f64 + 0.5) * cd;
        let (iy, ry) = frac((sy_top - yc) / csy);
        for c in 0..dst.width {
            let xc = dx0 + (c as f64 + 0.5) * cd;
            let (ix, rx) = frac((xc - sx0) / csx);
            let mut sum = 0.0f64;
            let mut div = 0.0f64;
            for (dr, my) in [(0, ry), (1, 1.0 - ry)] {
                let row = iy + dr;
                if row < 0 || row >= sh {
                    continue;
                }
                for (dc, mx) in [(0, rx), (1, 1.0 - rx)] {
                    let col = ix + dc;
                    if col < 0 || col >= sw {
                        continue;
                    }
                    let k = row as usize * src.width + col as usize;
                    if src.mask[k] || !src.z[k].is_finite() {
                        continue;
                    }
                    let w = mx * my;
                    sum += src.z[k] * w;
                    div += w;
                }
            }
            // Полный вес GDAL не делит вовсе, а меньше 1e-5 считает пустотой.
            out[r * dst.width + c] = if div == 1.0 {
                single(sum)
            } else if div < 0.00001 {
                f64::NAN
            } else {
                single(sum / div)
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geotiff::Grid;

    fn grid(width: usize, height: usize, cell: f64, xmin: f64, ymin: f64, z: &[f64]) -> Grid {
        let mut g = Grid::from_geotransform(width, height, xmin, ymin, cell);
        g.z = z.to_vec();
        g.mask = z.iter().map(|v| !v.is_finite()).collect();
        g
    }

    /// 4x4 -> 2x2 средним: эталон GDAL average.
    #[test]
    fn average_halves_the_grid() {
        let z: Vec<f64> = (0..16).map(f64::from).collect();
        let src = grid(4, 4, 1.0, 0.0, 0.0, &z);
        let dst = grid(2, 2, 2.0, 0.0, 0.0, &[0.0; 4]);
        let out = average(&src, &dst);
        assert_eq!(out, vec![2.5, 4.5, 10.5, 12.5]);
    }

    /// 3x3 -> 2x2 средним: веса по площади пересечения.
    #[test]
    fn average_weights_partial_cells() {
        let z: Vec<f64> = (0..9).map(f64::from).collect();
        let src = grid(3, 3, 1.0, 0.0, 0.0, &z);
        let dst = grid(2, 2, 1.5, 0.0, 0.0, &[0.0; 4]);
        let out = average(&src, &dst);
        let want = [4.0 / 3.0, 8.0 / 3.0, 16.0 / 3.0, 20.0 / 3.0];
        // Канал GDAL - Float32, поэтому дробь сверяется в одинарной точности.
        for (a, b) in out.iter().zip(want) {
            assert_eq!((*a as f32).to_bits(), (b as f32).to_bits(), "{a} != {b}");
        }
    }

    /// 4x4 -> 8x8 билинейной: значения из gdal.Warp.
    #[test]
    fn bilinear_refines_the_grid() {
        let z: Vec<f64> = (0..16).map(f64::from).collect();
        let src = grid(4, 4, 1.0, 0.0, 0.0, &z);
        let dst = grid(8, 8, 0.5, 0.0, 0.0, &[0.0; 64]);
        let out = bilinear(&src, &dst);
        assert!((out[0] - 0.0).abs() < 1e-12);
        assert!((out[1] - 0.25).abs() < 1e-12);
        assert!((out[2] - 0.75).abs() < 1e-12);
        assert!((out[8] - 1.0).abs() < 1e-12);
        assert!((out[9] - 1.25).abs() < 1e-12);
        assert!((out[63] - 15.0).abs() < 1e-12);
    }

    /// 3x3 -> 2x2 билинейной: эталон gdal.Warp.
    #[test]
    fn bilinear_at_ratio_two_thirds() {
        let z: Vec<f64> = (0..9).map(f64::from).collect();
        let src = grid(3, 3, 1.0, 0.0, 0.0, &z);
        let dst = grid(2, 2, 1.5, 0.0, 0.0, &[0.0; 4]);
        let out = bilinear(&src, &dst);
        let want = [1.0, 2.5, 5.5, 7.0];
        for (a, b) in out.iter().zip(want) {
            assert!((a - b).abs() < 1e-12, "{a} != {b}");
        }
    }

    /// Пропуски источника не тянут среднее вниз: вес пересчитывается.
    #[test]
    fn nodata_is_left_out() {
        let mut z: Vec<f64> = (0..4).map(f64::from).collect();
        z[0] = f64::NAN;
        let src = grid(2, 2, 1.0, 0.0, 0.0, &z);
        let dst = grid(1, 1, 2.0, 0.0, 0.0, &[0.0]);
        let out = average(&src, &dst);
        assert!((out[0] - 2.0).abs() < 1e-12, "{}", out[0]);
        let out_b = bilinear(&src, &dst);
        assert!((out_b[0] - 2.0).abs() < 1e-12, "{}", out_b[0]);
    }
}
