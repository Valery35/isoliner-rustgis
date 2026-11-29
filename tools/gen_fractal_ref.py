# Isoliner для RustGIS.
# Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
# SPDX-License-Identifier: Apache-2.0
"""Эталон 7.01 и 7.02 для tests/raster_cmd.rs.

Берёт tests/data/dem_small.tif, считает карту фрактальной размерности
`grid_isolines/fractal.py` (окно 8, четыре шага вариограммы) и
box-counting маски по порогу 0.5. Карты D и H пишутся сырыми float32
little-endian, nodata -9999, итоговые числа - в JSON.

Запуск питоном QGIS (нужны GDAL и NumPy):
    python-qgis.bat tools/gen_fractal_ref.py <grid_isolines>
"""

import json
import os
import sys

import numpy as np
from osgeo import gdal

gdal.UseExceptions()

WINDOW = 8
MAX_LAG = 4
THRESHOLD = 0.5


def main(module_dir):
    sys.path.insert(0, module_dir)
    import fractal

    out = os.path.join(os.path.dirname(__file__), "..", "tests", "data")
    ds = gdal.Open(os.path.join(out, "dem_small.tif"))
    b = ds.GetRasterBand(1)
    z = b.ReadAsArray().astype(np.float64)
    nd = b.GetNoDataValue()
    if nd is not None:
        z = np.where(z == nd, np.nan, z)

    d, h = fractal.fractal_dimension_map(z, window=WINDOW, max_lag=MAX_LAG)
    dg, hg = fractal.fractal_dimension_global(z, max_lag=MAX_LAG)
    for name, arr in (("d", d), ("h", h)):
        v = np.where(np.isfinite(arr), arr, -9999.0).astype("<f4")
        v.tofile(os.path.join(out, "dem_small_fractal_%s.f32" % name))

    mask = np.isfinite(z) & (z > THRESHOLD)
    bd, sizes, counts = fractal.box_count_dimension(mask)
    meta = {
        "d_global": float(dg),
        "h_global": float(hg),
        "box_d": float(bd),
        "sizes": [int(s) for s in sizes],
        "counts": [int(c) for c in counts],
    }
    with open(os.path.join(out, "dem_small_fractal.json"), "w",
              encoding="utf-8") as fh:
        json.dump(meta, fh)
    print(meta)


if __name__ == "__main__":
    main(sys.argv[1])
