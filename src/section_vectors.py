"""Build selectable display layers for RustGIS in a section-local metric frame."""
from qgis.core import QgsFeatureRequest, QgsJsonExporter, QgsVectorLayer


def section_vectors(outputs, directory):
    layers = {}
    sections = {}
    for item in outputs:
        key = item["key"]
        if key not in ("OUTPUT", "OUTPUT_STICKS", "OUTPUT_LABELS", "OUTPUT_ANCHORS"):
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
            if section not in sections:
                sections[section] = geom.boundingBox().center()

    result = []
    for index, ((section_id, name), origin) in enumerate(sorted(sections.items())):
        parts = []
        # Import aids below the two line layers; keep intervals active on top.
        for key in ("OUTPUT_ANCHORS", "OUTPUT_LABELS", "OUTPUT_STICKS", "OUTPUT"):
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
                    geom.translate(-origin.x(), -origin.y())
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
            result.append(dict(name=name, origin=[origin.x(), origin.y()], parts=parts))
    return result
