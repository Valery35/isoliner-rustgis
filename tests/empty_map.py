"""Run with Python 3, rustc, a RustGIS 0.10+ CLI and a native Isoliner package.

    python tests/empty_map.py PATH_TO_RUSTGIS_CLI PATH_TO_PLUGIN_OR_DEV_FOLDER
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zipfile


def run_tool(cli, plugin, tmp, env, tool, params):
    project = tmp / (tool + ".rgis")
    command = {"tool": "plugin:isoliner/" + tool, "params": params}
    # Each process starts a new project. Never supply --data or --sample.
    subprocess.run([cli, "run", "--no-plugins", "--plugin", plugin,
                    "--cmd", "gp.run=" + json.dumps(command), "--save", project],
                   env=env, check=True, timeout=90)
    return json.loads(project.read_text(encoding="utf-8"))


def check(cli, plugin, tmp):
    env = dict(os.environ, TMPDIR=str(tmp), TEMP=str(tmp), TMP=str(tmp))
    land = run_tool(cli, plugin, tmp, env, "landxml-demo-file", {})
    assert land["maps"][0]["layers"] == []
    table, = land["tables"]
    columns = [field["name"] for field in table["fields"]]
    written = set()
    for row in table["features"]:
        fields = dict(zip(columns, row["attrs"]))
        path = Path(fields["path"]["Text"])
        assert path.name == fields["file"]["Text"]
        assert ET.parse(path).getroot().tag.rsplit("}", 1)[-1] == "LandXML"
        written.add(path.name)
    examples = Path(__file__).resolve().parents[1] / "data" / "landxml"
    assert len(written) == len(table["features"]) == 10
    assert written == {p.name for p in examples.glob("*.xml")}

    folder = tmp / "Примеры 8.03"
    folder.mkdir()
    run_tool(cli, plugin, tmp, env, "landxml-demo-file", {"folder": str(folder)})
    assert {f.name for f in folder.glob("*.xml")} == written
    for name in written:
        assert ET.parse(folder / name).getroot().tag.rsplit("}", 1)[-1] == "LandXML"

    # Replace only the external HTTP client. The tool declaration, dispatch,
    # bounds, OSM parser, output conversion and host layer insertion stay real.
    stub = Path(__file__).parent / "data" / "overpass_stub.rs"
    curl = tmp / "curl"
    if os.name == "nt":
        # Windows searches the calling executable's directory before PATH.
        # Work on a private copy so installed packages are never modified.
        package = tmp / "isoliner-test-package"
        if plugin.is_dir():
            shutil.copytree(plugin, package)
        else:
            with zipfile.ZipFile(plugin) as archive:
                archive.extractall(package)
        manifest = json.loads((package / "plugin.json").read_text(encoding="utf-8-sig"))
        executable = package / manifest["run"]["windows"][0]
        assert executable.is_file()
        curl = executable.with_name("curl.exe")
        plugin = package
    subprocess.run(["rustc", str(stub), "-o", str(curl)], check=True)
    env.update(PATH=str(tmp) + os.pathsep + env["PATH"],
               ISOLINER_OVERPASS_URL="https://overpass.invalid/control")
    osm = run_tool(cli, plugin, tmp, env, "topobase-osm-tool", {
        "west": 7.65, "south": 45.97, "east": 7.67, "north": 45.99,
        "peaks": True, "watercourses": False, "waterbodies": False,
        "breaks": False, "coastline": False, "timeout": 10,
    })
    assert osm["tables"] == []
    layer, = osm["maps"][0]["layers"]
    dataset = layer["dataset"]
    feature, = dataset["features"]
    fields = dict(zip((f["name"] for f in dataset["fields"]), feature["attrs"]))
    assert fields["osm_id"] == {"Int": 17} and fields["name"] == {"Text": "Control peak"}
    assert feature["geometry"] == {"Point": {"x": 7.66, "y": 45.98}}
    print("8.03: 1 table, 10 readable LandXML files. 2.02: first layer, 1 control peak.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("plugin", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        check(args.cli.resolve(), args.plugin.resolve(), Path(directory))
