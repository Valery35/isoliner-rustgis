"""Draw the engineering XY from 4.02 on individual RustGIS layout sheets."""
import base64
from collections import defaultdict
import json
from qgis.core import QgsVectorLayer
from qgis.PyQt.QtCore import QByteArray, QBuffer, QIODevice, QPointF, Qt
from qgis.PyQt.QtGui import QColor, QImage, QPainter, QPen, QPolygonF


def section_sheets(outputs, directory):
    sections = defaultdict(lambda: {"sticks": [], "intervals": []})
    for key, group in (("OUTPUT_STICKS", "sticks"), ("OUTPUT", "intervals")):
        for output in outputs:
            if output["key"] != key:
                continue
            layer = QgsVectorLayer(output["path"], key, "ogr")
            if not layer.isValid():
                raise ValueError(f"Cannot read section drawing: {output['path']}")
            # 4.02 appends the computed colour after all user fields.
            color_field = layer.fields().names()[-1]
            for feature in layer.getFeatures():
                geometry = feature.geometry()
                if geometry.isEmpty():
                    continue
                section = (int(feature["sec_id"]), str(feature["sec"]))
                color = QColor(str(feature[color_field])) if group == "intervals" else QColor("#374151")
                paths = geometry.asMultiPolyline() if geometry.isMultipart() else [geometry.asPolyline()]
                for path in paths:
                    if len(path) >= 2:
                        sections[section][group].append((path, color))
    sheets = []
    for index, ((_, name), groups) in enumerate(sorted(sections.items())):
        paths = groups["sticks"] + groups["intervals"]
        vertices = [point for path, _ in paths for point in path]
        xmin = min(p.x() for p in vertices)
        xmax = max(p.x() for p in vertices)
        ymin = min(p.y() for p in vertices)
        ymax = max(p.y() for p in vertices)
        width, height, margin = 2800, 1400, 32
        scale = min((width - 2*margin) / max(xmax-xmin, 1e-9),
                    (height - 2*margin) / max(ymax-ymin, 1e-9))
        # Crop excess space without changing the horizontal/vertical scale ratio.
        width = max(80, round((xmax-xmin)*scale) + 2*margin)
        height = max(80, round((ymax-ymin)*scale) + 2*margin)
        image = QImage(width, height, QImage.Format.Format_RGB32)
        image.fill(QColor("white"))
        painter = QPainter(image)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        try:
            for group, thickness in (("sticks", 9), ("intervals", 6)):
                for path, color in groups[group]:
                    pen = QPen(color, thickness)
                    pen.setCapStyle(Qt.PenCapStyle.RoundCap)
                    painter.setPen(pen)
                    painter.drawPolyline(QPolygonF([
                        QPointF(margin+(p.x()-xmin)*scale, margin+(ymax-p.y())*scale)
                        for p in path]))
        finally:
            painter.end()
        raw = QByteArray()
        buffer = QBuffer(raw)
        buffer.open(QIODevice.OpenModeFlag.WriteOnly)
        if not image.save(buffer, "PNG"):
            raise ValueError("Cannot encode the section preview")
        buffer.close()
        drawing_width = min(280, 160 * width / height)
        drawing_height = drawing_width * height / width
        title = f"4.02 · {name}"
        elements = [
            dict(id=1, name=name, x=8, y=4, w=280, h=10, visible=True,
                 kind={"Text": dict(text=title, size=16, color=[30,41,59,255], bold=True)}),
            dict(id=2, name=name, x=8, y=15, w=drawing_width, h=drawing_height, visible=True,
                 kind={"Picture": {"image":base64.b64encode(bytes(raw)).decode("ascii")}})]
        path = directory / f"section-{index+1}.rgislayout"
        path.write_text(json.dumps(dict(format=2, name=title, width=max(100, drawing_width+16),
                            height=drawing_height+23, elements=elements, next_id=3),
                            ensure_ascii=False), encoding="utf-8")
        sheets.append(str(path))
    return sheets
