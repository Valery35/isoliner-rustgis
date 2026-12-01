"""Build selectable display layers for RustGIS in a section-local metric frame."""
import hashlib
import json
from qgis.core import (QgsCoordinateReferenceSystem, QgsCoordinateTransform, QgsFeatureRequest,
                       QgsJsonExporter, QgsProject, QgsVectorLayer)


def section_frames(definition):
    frames = {}
    if not definition:
        return frames
    layer = QgsVectorLayer(str(definition), "section definition", "ogr")
    if not layer.isValid():
        raise ValueError(f"Cannot read section definition: {definition}")
    fields = layer.fields().names()
    transform = QgsCoordinateTransform(layer.crs(), QgsCoordinateReferenceSystem("EPSG:4326"),
                                       QgsProject.instance())
    for feat in layer.getFeatures():
        if feat.geometry().isEmpty() or not {"sec_id", "sec"}.issubset(fields):
            continue
        section = int(feat["sec_id"]), str(feat["sec"])
        geom = feat.geometry()
        if transform.isValid():
            geom.transform(transform)
        path = [[round(p.x(), 8), round(p.y(), 8)] for p in geom.vertices()]
        settings = {k: str(feat[k]) for k in ("vex", "ox", "oy", "step", "zmin", "zmax")
                    if k in fields}
        signature = json.dumps([section, path, settings], ensure_ascii=False).encode("utf-8")
        key = hashlib.sha256(signature).hexdigest()[:12]
        frames[section] = (key, [float(settings.get(k, 0) or 0) for k in ("ox", "oy")])
    return frames


def section_vectors(outputs, directory, definition):
    layers = {}
    sections = set()
    frames = section_frames(definition)
    order = ("OUTPUT_2D", "OUTPUT_SURF", "OUTPUT_AXES", "OUTPUT_CORNERS_V", "OUTPUT_CORNERS",
             "OUTPUT_TABLE", "OUTPUT_ANCHORS", "OUTPUT_LABELS", "OUTPUT_STICKS", "OUTPUT")
    for item in outputs:
        key = item["key"]
        if key not in order:
            continue
        layer = QgsVectorLayer(item["path"], key, "ogr")
        if not layer.isValid():
            raise ValueError(f"Cannot open section layer: {item['path']}")
        layers[key] = layer
        for feat in layer.getFeatures():
            geom = feat.geometry()
            if geom.isEmpty():
                continue
            section = int(feat["sec_id"]), str(feat["sec"])
            sections.add(section)

    result = []
    for index, section in enumerate(sorted(sections)):
        section_id, name = section
        frame_id, origin = frames.get(section, (None, [0.0, 0.0]))
        parts = []
        # Import aids below the two line layers; keep intervals active on top.
        for key in order:
            layer = layers.get(key)
            if layer is None:
                continue
            request = QgsFeatureRequest().setFilterExpression(f'"sec_id" = {section_id}')
            exporter = QgsJsonExporter(layer, 12)
            exporter.setTransformGeometries(False)
            path = directory / f"section-{index + 1}-{key}.geojson"
            count = 0
            with path.open("w", encoding="utf-8") as stream:
                # RustGIS works in earth CRSs. Only the display copy uses this
                # planar canvas; original engineering coordinates stay in the GPKG.
                stream.write('{"type":"FeatureCollection","crs":{"type":"name",'
                             '"properties":{"name":"EPSG:3857"}},"features":[')
                for feat in layer.getFeatures(request):
                    geom = feat.geometry()
                    if geom.isEmpty() or str(feat["sec"]) != name:
                        continue
                    geom.translate(-origin[0], -origin[1])
                    feat.setGeometry(geom)
                    if count:
                        stream.write(",")
                    stream.write(exporter.exportFeature(feat))
                    count += 1
                stream.write("]}")
            if count:
                part = dict(key=key, path=str(path), count=count)
                if key == "OUTPUT":
                    part["color_field"] = layer.fields().names()[-1]
                parts.append(part)
        if parts:
            result.append(dict(name=name, frame=frame_id, origin=origin, parts=parts))
    return result
