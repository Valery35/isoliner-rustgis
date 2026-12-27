"""Run native file workflows through RustGIS CLI against an unpacked build."""
import csv
import json
import math
import os
from pathlib import Path
import sys
import tempfile
from empty_map import run_tool


def check(cli, plugin, tmp):
    def run(name, **kwargs):
        project = run_tool(cli, plugin, tmp, os.environ, name + "-file", kwargs)
        table, = project["tables"]
        keys = [field["name"] for field in table["fields"]]
        paths = [Path(row["attrs"][keys.index("path")]["Text"]) for row in table["features"]]
        assert paths and all(p.stat().st_size > 0 for p in paths)
        return {p.name: str(p) for p in paths}

    run("terrain-example", rows=40, cols=60, cell=15)
    beds = run("beds-example")
    built = run("beds-build", file=beds["wells.csv"], dem=beds["roof.tif"])
    layers = Path(built["layers.txt"]).read_text(encoding="utf-8")
    assert len(layers.split(";")) == 6
    run("stack-check", layers=layers)
    fixed = run("beds-correct", layers=layers, file=beds["wells.csv"], sigma=0.5)
    with open(fixed["corrections.csv"]) as f:
        assert all(int(r["corrected"]) > 0 for r in csv.DictReader(f))
    run("stack-check", layers=Path(fixed["layers.txt"]).read_text(encoding="utf-8"))
    river = run("river-example")
    rating = run("river-rating", file=river["sections.csv"])
    with open(rating["curves.csv"]) as f:
        ref = next(r for r in csv.DictReader(f) if float(r["level"]) == 99.5)
        assert math.isclose(float(ref["q"]), 40 * (40 / 24) ** (2 / 3) * .02 / .03)
    flood = run("river-flood", file=rating["curves.csv"], dem=river["valley.tif"], discharge=30)
    polygons = json.loads(Path(flood["flood.geojson"]).read_text())["features"]
    assert len(polygons) == 601
    assert sum(row["properties"]["area_m2"] for row in polygons) == 601 * 25 * 5
    def write(name, kind, coords, **props):
        obj = dict(type="Feature", properties=props, geometry=dict(type=kind, coordinates=coords))
        f = tmp / (name + ".geojson")
        f.write_text(json.dumps(dict(type="FeatureCollection", features=[obj])))
        return str(f)

    def features(result):
        return json.loads(Path(next(iter(result.values()))).read_text())["features"]

    axis = write("section", "LineString", [[0, 0], [5, 0], [5, 5]])
    point = write("point", "Point", [5, 3, 10], hole_id="A", depth=7)
    line = write("line", "LineString", [[1, -2, 1], [1, 2, 5]])
    triangle = write("triangle", "Polygon", [[[1,-2,3],[1,2,3],[1,0,9],[1,-2,3]]])
    proj = run("drawing-project", axis=axis, objects=point, vex=2)
    assert features(proj)[0]["geometry"]["coordinates"] == [8, 20]
    back = run("drawing-inverse", axis=axis, objects=proj["Point.geojson"], vex=2)
    assert features(back)[0]["geometry"]["coordinates"] == [5, 3, 10]
    cross = run("drawing-cross", axis=axis, objects=line)
    assert features(cross)[0]["geometry"]["coordinates"] == [1, 3]
    face = run("drawing-tin", axis=axis, objects=triangle)
    assert sorted(features(face)[0]["geometry"]["coordinates"]) == [[1,3],[1,9]]
    hole = run("drawing-wells", axis=axis, objects=point)
    assert features(hole)[0]["geometry"]["coordinates"] == [[8,10],[8,3]]
    grade = run("profile-grade", axis=axis, objects=point)
    assert features(grade)[0]["geometry"]["coordinates"][-1] == [5,5,10]
    site = write("site", "Point", [500100,6499900])
    path = write("path", "LineString", [[500100,6499900],[500200,6499900]])
    run("drawing-shaft", axis=site, layers=beds["roof.tif"], radius=20)
    run("drawing-grids", axis=path, layers=beds["roof.tif"])
    run("circle-votes", dem=beds["roof.tif"], low=60, high=150)
    example = run("lineament-demo")
    anomaly = features(run("lineament-anomaly", lines=example["result.geojson"], cell=250))
    assert len(anomaly) == 1 and anomaly[0]["properties"]["nodes"] == 1
    assert 66 < anomaly[0]["properties"]["index"] < 100
    demo = run("geo-example")
    samples = demo["samples.geojson"]
    drift = demo["drift.tif"]
    probabilities = run("geo-indicator", objects=samples, dem=drift)
    assert len(probabilities) == 4
    run("geo-drift", objects=samples, dem=drift)
    sgs = run("geo-sgs", objects=samples, dem=drift, count=2, seed=123)
    first = Path(sgs["sgs_1.tif"]).read_bytes()
    assert first != Path(sgs["sgs_2.tif"]).read_bytes()
    again = run("geo-sgs", objects=samples, dem=drift, seed=123)
    assert first == Path(again["sgs_1.tif"]).read_bytes()
    density = run("geo-support", objects=samples, dem=drift)
    with open(density["balance.csv"]) as f:
        balance = next(csv.DictReader(f))
        assert math.isclose(float(balance["placed"]), 80.)
    print("PASS geostatistics, reproducible simulations and mass conservation")
    print("PASS ten section, grading and lineament workflows")
    print("PASS relief, stack build/check/correction, rating curves and flood")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        check(sys.argv[1], sys.argv[2], Path(temp))
