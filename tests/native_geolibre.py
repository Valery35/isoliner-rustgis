"""Probe native RustGIS + GeoLibre capabilities independently of the Isoliner bridge."""
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile


def check(cli, folder):
    env = {k: v for k, v in os.environ.items()
           if "QGIS" not in k.upper() and not k.upper().startswith("PYTHON")}
    env["PATH"] = os.pathsep.join(p for p in env["PATH"].split(os.pathsep)
                                 if "qgis" not in p.lower() and "osgeo4w" not in p.lower())
    src = folder / "cross.geojson"
    edges = folder / "edges.geojson"
    nodes = folder / "nodes.gpkg"
    density = folder / "density.tif"
    src.write_text(json.dumps({"type": "FeatureCollection", "features": [
        {"type": "Feature", "properties": {"id": i},
         "geometry": {"type": "LineString", "coordinates": coords}}
        for i, coords in enumerate([[[60, 57], [60.002, 57]],
                                    [[60.001, 56.999], [60.001, 57.001]]])
    ]}), encoding="utf-8")
    args = [cli, "run", "--no-plugins", "--data", src]

    def command(name, **params):
        args.extend(["--cmd", name + "=" + json.dumps(params)])

    def run(tool, **params):
        command("gp.run", tool="geolibre:" + tool, params=params)

    run("split_lines_at_intersections", input="cross", snap_tolerance=0.05, output="split")
    command("share.exportLayer", layer="split", path=str(edges))
    run("network_node_degree", input="split", snap_tolerance=0.05, output="nodes")
    command("share.exportLayer", layer="nodes", path=str(nodes), tableName="junctions")
    run("line_density", input="cross", search_radius=50, cell_size=10, output="density")
    command("share.exportRaster", layer="density", path=str(density))
    subprocess.run(args, env=env, check=True, timeout=120)
    assert len(json.loads(edges.read_text(encoding="utf-8"))["features"]) == 4
    with closing(sqlite3.connect(nodes)) as db:
        degrees = [row[0] for row in db.execute("SELECT degree FROM junctions ORDER BY degree")]
        assert degrees == [1, 1, 1, 1, 4], degrees
    with density.open("rb") as raster:
        assert raster.read(4) in (b"II*\0", b"MM\0*")
    print("PASS: 4 edges, degrees", degrees, "and a density TIFF")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(sys.argv[1] if len(sys.argv) > 1 else "rustgis-cli", Path(tmp))
