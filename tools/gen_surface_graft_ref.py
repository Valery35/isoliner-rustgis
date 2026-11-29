# Isoliner для RustGIS.
# Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
# SPDX-License-Identifier: Apache-2.0
"""Эталон 1.12 для tests/raster_cmd.rs.

Строит две поверхности (подробную 20x20 с ячейкой 1 и региональную 10x10 с
ячейкой 2), зону врезки 6..14 и прогоняет `dem_merge.merge` модуля так же,
как это делает `SurfaceGraftAlgorithm`: GDAL Warp на сетку результата,
растеризация маски OGR, сшивка. Два случая:

- `graft_cell1` - ячейка результата 1 (билинейная выборка региональной);
- `graft_cell2` - ячейка результата 2 (осреднение подробной по площади).

Результаты пишутся сырыми float32 little-endian, nodata -9999, числа
отчёта - в JSON.

Запуск питоном QGIS (нужны GDAL, OGR и NumPy):
    python-qgis.bat tools/gen_surface_graft_ref.py <grid_isolines>
"""

import json
import os
import sys

import numpy as np
from osgeo import gdal, ogr

gdal.UseExceptions()

CELL = 1.0
N = 20
MASK_BOX = (6.0, 6.0, 14.0, 14.0)


def write_tif(path, z, cell, xmin, ymin):
    h, w = z.shape
    ds = gdal.GetDriverByName("GTiff").Create(path, w, h, 1, gdal.GDT_Float32)
    ds.SetGeoTransform((xmin, cell, 0, ymin + h * cell, 0, -cell))
    ds.GetRasterBand(1).WriteArray(z.astype(np.float32))
    ds = None


def rasterize_box(gt, nx, ny):
    mem = gdal.GetDriverByName("MEM").Create("", nx, ny, 1, gdal.GDT_Byte)
    mem.SetGeoTransform(gt)
    mem.GetRasterBand(1).Fill(0)
    ds = ogr.GetDriverByName("Memory").CreateDataSource("mask")
    lyr = ds.CreateLayer("mask", geom_type=ogr.wkbPolygon)
    x0, y0, x1, y1 = MASK_BOX
    ring = ogr.Geometry(ogr.wkbLinearRing)
    for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)):
        ring.AddPoint(x, y)
    poly = ogr.Geometry(ogr.wkbPolygon)
    poly.AddGeometry(ring)
    feat = ogr.Feature(lyr.GetLayerDefn())
    feat.SetGeometry(poly)
    lyr.CreateFeature(feat)
    gdal.RasterizeLayer(mem, [1], lyr, burn_values=[1])
    return mem.GetRasterBand(1).ReadAsArray().astype(bool)


def to_target(src_path, gt, nx, ny, cell, rule):
    """Как `_to_target` модуля: GDAL Warp на сетку результата."""
    x0, _c, _r, y_top, _c2, _r2 = gt
    y0 = y_top - ny * cell
    x1 = x0 + nx * cell
    src = gdal.Open(src_path)
    band = src.GetRasterBand(1)
    nd = band.GetNoDataValue()
    kw = dict(format="MEM", outputBounds=(x0, y0, x1, y_top),
              xRes=cell, yRes=cell, dstNodata=-9999.0,
              outputType=gdal.GDT_Float32, resampleAlg=rule)
    if nd is not None:
        kw["srcNodata"] = nd
    out = gdal.Warp("", src, **kw)
    arr = out.GetRasterBand(1).ReadAsArray().astype(np.float64)
    return np.where(arr == -9999.0, np.nan, arr)


def run_case(dm, name, fine_path, reg_path, cell, width_cells, mode):
    gt, nx, ny = dm.grid_from_extent(0.0, 0.0, N * CELL, N * CELL, cell)
    fine_cell = CELL
    reg_cell = 2.0
    fine = to_target(fine_path, gt, nx, ny, cell,
                     dm.resample_rule(fine_cell, cell))
    reg = to_target(reg_path, gt, nx, ny, cell,
                    dm.resample_rule(reg_cell, cell))
    mask = rasterize_box(gt, nx, ny)
    width_px = width_cells * reg_cell / cell
    merged, rep = dm.merge(fine, reg, mask, width_px=width_px,
                           shift_mode=mode)
    seam, background = dm.seam_step(merged, mask, width_px)
    data = np.where(np.isfinite(merged), merged, -9999.0).astype("<f4")
    out = os.path.join(os.path.dirname(__file__), "..", "tests", "data")
    data.tofile(os.path.join(out, f"{name}.f32"))
    meta = {
        "nx": int(nx), "ny": int(ny), "cell": float(cell),
        "xmin": float(gt[0]), "ymin": float(gt[3] - ny * cell),
        "mask_cells": int(np.count_nonzero(mask)),
        "width_px": float(width_px),
        "overlap": int(rep["overlap"]),
        "median": float(rep["median"]),
        "p05": float(rep["p05"]),
        "p95": float(rep["p95"]),
        "after_median": float(rep["after"]["median"]),
        "seam": float(seam),
        "background": float(background),
        "holes": int(np.count_nonzero(~np.isfinite(merged))),
    }
    with open(os.path.join(out, f"{name}.json"), "w", encoding="utf-8") as fh:
        json.dump(meta, fh)
    print(name, meta)


def main(module_dir):
    sys.path.insert(0, module_dir)
    import dem_merge as dm

    out = os.path.join(os.path.dirname(__file__), "..", "tests", "data")
    x = np.arange(N) + 0.5
    y = N - (np.arange(N) + 0.5)
    xx, yy = np.meshgrid(x, y)
    fine = 100.0 + 0.5 * xx + 0.2 * yy + 1.5 * np.sin(xx / 3.0) \
        + np.cos(yy / 4.0)
    xr = np.arange(N // 2) * 2.0 + 1.0
    yr = N - (np.arange(N // 2) * 2.0 + 1.0)
    xrr, yrr = np.meshgrid(xr, yr)
    reg = 95.0 + 0.5 * xrr + 0.2 * yrr
    fine_path = os.path.join(out, "graft_fine.tif")
    reg_path = os.path.join(out, "graft_regional.tif")
    write_tif(fine_path, fine, CELL, 0.0, 0.0)
    write_tif(reg_path, reg, 2.0, 0.0, 0.0)

    run_case(dm, "graft_cell1", fine_path, reg_path, 1.0, 2.0, "median")
    run_case(dm, "graft_cell2", fine_path, reg_path, 2.0, 1.0, "median")


if __name__ == "__main__":
    main(sys.argv[1])
