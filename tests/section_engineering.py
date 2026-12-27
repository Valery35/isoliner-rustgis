"""Run with the RustGIS 0.13+ CLI, Isoliner plugin and QGIS configured."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from osgeo import ogr


def check(cli, plugin, folder):
    project = folder / "base.rgis"

    def run(commands, source=None, save=None):
        args = [cli, "run", "--no-plugins", "--plugin", plugin]
        if source:
            args.extend(["--project", source])
        for command, params in commands:
            args.extend(["--cmd", command + "=" + json.dumps(params)])
        if save:
            args.extend(["--save", save])
        subprocess.run(args, check=True, timeout=120)

    commands = []
    for name, x in [("A", 1000), ("B", 1500)]:
        commands.append(("map.rename" if name == "A" else "map.new", {"name": name}))
        commands.append(("map.projection", {"type": "engineering"}))
        for layer, wkt in [("section", f"LINESTRING ({x} 2000,{x+60} 2080)"),
                           ("draw", "POINT (25 5000)")]:
            commands.append(("layer.addDataText", {
                "name": layer, "fileName": layer + ".csv", "wkt": "wkt",
                "text": f'vex,wkt\n1,"{wkt}"\n', "crs": "engineering",
            }))
    run(commands, save=project)
    counts = {"A": 2, "B": 2}
    for index, name in enumerate(["A", "B", "A", "B"]):
        saved = folder / f"result-{index}.rgis"
        add = index != 3
        run([("map.activate", {"name": name}),
             ("plugin:isoliner/section-unproject", {
                 "q_line_def": "section", "q_input": "draw", "q_output": True,
                 "add_outputs": add,
             })], project, saved)
        project = saved
        maps = json.loads(saved.read_text(encoding="utf-8"))["maps"]
        counts[name] += int(add)
        assert {m["name"]: len(m["layers"]) for m in maps} == counts
        if not add:
            continue
        layers = next(m["layers"] for m in maps if m["name"] == name)
        output = folder / f"saved-{index}.gpkg"
        run([("share.exportLayer", {"layer": max(l["id"] for l in layers),
                                    "path": str(output)})], project)
        dataset = ogr.Open(str(output))
        layer = dataset.GetLayer(0)
        assert layer.GetFeatureCount() == 1
        assert layer.GetSpatialRef().IsLocal()
        feature = layer.GetNextFeature()
        point = feature.GetGeometryRef().GetPoint()
        assert point == (1015 if name == "A" else 1515, 2020, 5000), point
        print(name, point, flush=True)
        feature = layer = dataset = None


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(directory))
