"""Export the bilingual Tools catalogue with the installed QGIS Processing API.

Run with python-qgis, passing the parent directory of grid_isolines.
"""
import json
import os
from pathlib import Path
import sys

from qgis.core import Qgis, QgsApplication, QgsProcessingParameterNumber

root = Path(__file__).resolve().parents[1]
sys.path[:0] = [sys.argv[1], str(Path(os.environ["QGIS_PREFIX_PATH"]) / "python/plugins")]
from processing.core.Processing import Processing
from grid_isolines import i18n
from grid_isolines.provider import GridIsolinesProvider


def parameter(p):
    kind = p.type()
    default = p.defaultValue()
    field = dict(key=p.name(), label=p.description(),
                 optional=bool(p.flags() & Qgis.ProcessingParameterFlag.Optional))
    if p.isDestination():
        kind = "string"
        default = "TEMPORARY_OUTPUT" if p.createByDefault() or not field["optional"] else ""
        field["hint"] = ("Путь нового результата или TEMPORARY_OUTPUT. Пустое поле пропускает необязательный результат."
                         if lang == "ru" else "New output path or TEMPORARY_OUTPUT. Leave optional outputs blank to skip.")
    elif kind in ("source", "vector", "raster", "file", "mesh"):
        kind = "file"
    elif kind == "enum":
        field.update(options=p.options(), multiple=p.allowMultiple())
    elif kind == "band":
        kind = "integer"
    elif kind == "number":
        if p.dataType() == QgsProcessingParameterNumber.Integer:
            kind = "integer"
    elif kind == "boolean":
        kind = "bool"
    elif kind in ("field", "extent", "crs", "multilayer"):
        multiple = kind == "multilayer" or (kind == "field" and p.allowMultiple())
        if multiple:
            field["hint"] = "Значения по одному на строку или через ;" if lang == "ru" else "One value per line or separated by semicolons"
        if kind == "extent":
            field["hint"] = "xmin, xmax, ymin, ymax [EPSG:код]" if lang == "ru" else "xmin, xmax, ymin, ymax [EPSG:code]"
        if kind == "crs" and hasattr(default, "authid"):
            default = default.authid()
        kind = "string"
    elif kind == "expression":
        kind = "string"
    elif kind != "string":
        raise ValueError(kind)
    field["kind"] = kind
    if default is not None:
        field["default"] = default
    return field


app = QgsApplication([], False)
app.initQgis()
Processing.initialize()
forms = {}
destinations = {}
for lang in ("en", "ru"):
    i18n.set_language(lang)
    provider = GridIsolinesProvider()
    QgsApplication.processingRegistry().addProvider(provider)
    for alg in provider.algorithms():
        code, title = alg.displayName().split(" ", 1)
        name = "processing_" + alg.name()
        for p in alg.parameterDefinitions():
            if p.isDestination():
                key = name.replace("_", "-") + "/" + p.name().lower()
                destinations[key] = p.defaultFileExtension() or "folder"
        tool = forms.setdefault(name, dict(code=code, name=name, title={}, help={}, params=[]))
        tool["title"][lang] = title
        tool["help"][lang] = ("Расчёт через QGIS Processing. Выберите входные файлы и укажите выходы."
                              if lang == "ru" else "Run with QGIS Processing. Select input files and output destinations.")
        for i, p in enumerate(alg.parameterDefinitions()):
            f = parameter(p)
            fields = tool["params"]
            if lang == "en":
                fields.append({k: v for k, v in f.items() if k not in ("label", "hint", "options")})
            target = fields[i]
            assert target["key"] == f["key"]
            for key in ("label", "hint"):
                if key in f:
                    target.setdefault(key, {})[lang] = f[key]
            if "options" in f:
                options = target.setdefault("options", [{} for _ in f["options"]])
                for item, value in zip(options, f["options"], strict=True):
                    item[lang] = value
    QgsApplication.processingRegistry().removeProvider(provider)
ordered = sorted(forms.values(), key=lambda t: t["code"])
(root / "data/processing_forms.json").write_text(json.dumps(ordered, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
(root / "data/destinations.json").write_text(json.dumps(destinations, sort_keys=True, indent=2) + "\n", encoding="utf-8")
os._exit(0)
