"""Exercise all ten commands using RustGIS CLI and installed QGIS Isoliner."""
import json
from pathlib import Path
import sqlite3
from contextlib import closing
import subprocess
import sys
import tempfile


def check(cli, plugin, folder):
    project = folder / "demo.rgis"

    def run(name, **params):
        command = "plugin:isoliner/processing-lineament-" + name
        args = [cli, "run", "--no-plugins", "--plugin", plugin]
        if name != "demo":
            args.extend(["--project", project])
        args.extend(["--cmd", command + "=" + json.dumps(params)])
        if name == "demo":
            args.extend(["--save", project])
        result = subprocess.run(args, capture_output=True, timeout=180)
        if result.returncode:
            raise RuntimeError((result.stderr + result.stdout).decode("utf8", "replace")[-1400:])
        reply = json.loads(result.stdout)
        outputs = {o["key"]: Path(o["path"]) for o in reply["outputs"]}
        print(name, list(outputs), flush=True)
        assert outputs and all(p.stat().st_size > 0 for p in outputs.values())
        assert all(o.get("added") or o["key"]=="STATS" or (name == "rose" and o["key"] == "OUTPUT") for o in reply["outputs"]), reply
        counts = {"demo": 3, "density": 3, "extract": 8, "merge": 3, "nodes": 3, "rings": 2, "compare": 3}
        for path in outputs.values():
            if path.suffix == ".gpkg":
                with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
                    table, epsg = db.execute("SELECT table_name, srs_id FROM gpkg_contents WHERE data_type='features'").fetchone()
                    assert epsg == 32640
                    count, = db.execute('SELECT count(*) FROM "' + table.replace('"', '""') + '"').fetchone()
                    if path.parent == folder and path.name != "removed.gpkg":
                        assert count > 0, (name, path)
                    else:
                        assert count == counts[name], (name, count)
        return outputs

    demo = run("demo", q_extent="450000,460000,6420000,6430000 [EPSG:32640]", q_seed=42, q_noise=.35)
    assert set(demo) == {"GRID", "RING_GRID", "OUTPUT", "H2", "H3"}
    assert len(json.loads(project.read_text("utf8"))["maps"][0]["layers"]) == 5
    run("shade", q_input="GRID", q_band=1)
    extracted = run("extract", q_input="GRID", q_band=1, q_percentile=95, q_smooth=2, q_min_pixels=12)
    scaled = run("extract", q_input="GRID", q_band=1, q_percentile=95, q_smooth=2,
                 q_min_pixels=12, q_levels=3, q_form="Scarps and edges",
                 q_output=str(folder / "scales.gpkg"), q_second="GRID", q_band2=1,
                 q_second_lines=str(folder/"other.gpkg"), q_stats=str(folder/"stats.csv"))
    assert {"OUTPUT","SECOND_LINES","STATS"} <= scaled.keys()
    run("merge", file_input=str(extracted["OUTPUT"]), q_gap=625, q_offset=50, q_angle=10, q_min_length=0)
    # A 64 x 64 elevation step tapers from 20 m to 6 m along its edge.
    weak_step = Path(__file__).resolve().parent / "data" / "weak_continuation.tif"
    for threshold, expected_length in [(100, 190), (60, 470)]:
        result = run("extract", file_input=str(weak_step), q_percentile=99, q_smooth=0,
                     q_min_pixels=4, q_weak_pct=threshold,
                     q_output=str(folder / f"edge-{threshold}.gpkg"))["OUTPUT"]
        with closing(sqlite3.connect(result.as_uri() + "?mode=ro", uri=True)) as db:
            table, = db.execute("SELECT table_name FROM gpkg_geometry_columns").fetchone()
            assert db.execute('SELECT len_m FROM "' + table.replace('"', '""') +
                              '"').fetchall() == [(expected_length,)]
    fragments = folder / "fragments.geojson"
    fragments.write_text(json.dumps({
        "type": "FeatureCollection",
        "crs": {"type": "name", "properties": {"name": "EPSG:32640"}},
        "features": [
            {"type": "Feature", "properties": {}, "geometry": {"type": "LineString",
             "coordinates": [[500000 + 55 * i, 6300000], [500050 + 55 * i, 6300000]]}}
            for i in range(3)
        ],
    }), encoding="utf-8")
    observed = run("merge", file_input=str(fragments), q_gap=10, q_observed=True,
                   q_output=str(folder / "observed.gpkg"))["OUTPUT"]
    with closing(sqlite3.connect(observed.as_uri() + "?mode=ro", uri=True)) as db:
        table, = db.execute("SELECT table_name FROM gpkg_geometry_columns").fetchone()
        rows = db.execute('SELECT len_m,n_parts,obs_m,gap_m FROM "' +
                          table.replace('"', '""') + '"').fetchall()
        assert rows == [(50, 3, 150, 10)] * 3, rows
    habitat = folder / "habitat.geojson"
    habitat.write_text(json.dumps({
        "type": "FeatureCollection",
        "crs": {"type": "name", "properties": {"name": "EPSG:32640"}},
        "features": [
            {"type": "Feature", "properties": {"kind": kind},
             "geometry": {"type": "LineString", "coordinates": [
                 [500000 + 10 * j, 6300000 + 100 * i] for j in range(40)]}}
            for i, kind in enumerate(["river", "ditch"])
        ],
    }), encoding="utf-8")
    natural = run("extract", more_natural=str(habitat), q_work_crs="EPSG:32640",
                  q_kind_field="kind", q_reject="\"kind\" = 'ditch'", q_span=100,
                  q_stride=10, q_deviation=15, q_sinuosity=1.05, q_inner=3,
                  q_point_gap=500, q_aspect=0, q_review=str(folder / "review.gpkg"),
                  q_output=str(folder / "natural.gpkg"))
    lit = run("extract", file_input=str(weak_step), q_auto_scale=True, q_light_min=1,
              q_span=100, q_percentile=99, q_min_pixels=4, q_output=str(folder / "lit.gpkg"))
    audited = run("merge", file_input=str(fragments), more_additional=str(habitat),
                  q_strict=True, q_observed=True, q_check_tol=10, q_dup_width=1,
                  q_dup_pct=90, q_duplicates=str(folder / "duplicates.gpkg"),
                  q_issues=str(folder / "issues.gpkg"), q_output=str(folder / "audited.gpkg"))
    linked = run("merge", file_input=str(fragments), q_include="$length >= 50",
                 q_gap=10, q_strict=True, q_observed=True, q_links=str(folder / "links.gpkg"),
                 q_output=str(folder / "linked.gpkg"))
    for result, counts in [(natural, {"OUTPUT": 1, "REVIEW": 1}), (lit, {"OUTPUT": 1}),
                           (audited, {"OUTPUT": 2, "DUPLICATES": 3, "ISSUES": 7}),
                           (linked, {"OUTPUT": 3, "LINKS": 2})]:
        for key, expected in counts.items():
            with closing(sqlite3.connect(result[key].as_uri() + "?mode=ro", uri=True)) as db:
                actual, = db.execute("SELECT feature_count FROM gpkg_ogr_contents").fetchone()
                assert actual == expected, (key, actual, expected)
    rose = run("rose", q_input="OUTPUT", q_bins=18, q_output=str(folder / "rose.html"),
               q_cell=500, q_window=750, q_roses=str(folder / "roses.gpkg"),
               q_axes=str(folder / "axes.gpkg"), q_turn=str(folder/"turn.tif"))
    assert {"ROSES", "AXES", "TURN"} <= rose.keys()
    assert rose["OUTPUT"] == folder / "rose.html" and "<svg" in rose["OUTPUT"].read_text("utf8")
    window = run("density", q_input="OUTPUT", q_cell=625, q_window=750, q_azimuth=90,
                 q_half_angle=30, q_coverage=str(folder / "coverage.tif"))
    assert set(window)=={"GRID", "COVERAGE"}
    masked = run("density", q_input="OUTPUT", file_mask=str(demo["OUTPUT"]),
                 q_mask_width=10, q_mask_angle=10, q_mask_cover=50, q_cell=625,
                 q_excluded=str(folder / "removed.gpkg"), q_impact=str(folder/"impact.tif"), q_classes=str(folder/"classes.tif"))
    assert set(masked) == {"GRID", "EXCLUDED", "IMPACT", "CLASSES"}
    assert "TOPOLOGY" in run("nodes", q_input="OUTPUT", q_cell=625, q_topology=str(folder/"topo.gpkg"))
    assert {"CENTRES","RADII"} <= run("rings", q_input="RING_GRID", q_band=1, q_min_radius=500, q_max_radius=2000, q_support=50,
        q_centres=str(folder/"density.tif"), q_radii=str(folder/"radius.tif")).keys()
    run("compare", q_input="OUTPUT", extra_network="H2", extra_network2="H3",
        q_magnetic="GRID", q_gravity="RING_GRID", q_distance=125, q_angle=10, q_cover=60)
    first = run("anomaly", q_input="OUTPUT", q_cell=625, q_window=750)
    stats = run("anomaly", file_previous=str(first["GRID"]), q_stability=str(folder/"stable.tif"),
                q_rank=str(folder/"rank.tif"), q_input="OUTPUT", q_cell=625, q_length_w=1, q_node_w=1, q_direction_w=1,
                q_window=750, q_grad=str(folder / "grad.tif"), q_cross=str(folder / "cross.tif"),
                q_elong=str(folder / "elong.tif"), q_boundaries=str(folder / "edges.gpkg"))
    assert set(stats) == {"GRID", "GRAD", "CROSS", "ELONG", "BOUNDARIES", "STABILITY", "RANK"}


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(sys.argv[1], Path(sys.argv[2]).resolve(), Path(tmp))
