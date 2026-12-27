"""Run an installed Isoliner Processing algorithm with a private QGIS project."""
import contextlib
from functools import partial
import json
import math
import os
from pathlib import Path
import sys
import traceback
import tempfile

from qgis.core import (
    Qgis, QgsApplication, QgsMapLayer, QgsProcessingContext, QgsProcessingFeedback,
    QgsProcessingParameterFolderDestination, QgsProject, QgsRasterLayer, QgsVectorLayer,
    QgsVectorFileWriter, QgsWkbTypes, QgsProcessingUtils,
)

class Feedback(QgsProcessingFeedback):
    def __init__(self):
        super().__init__()
        self.messages = []

    def pushInfo(self, info):
        self.messages.append(str(info))

    def pushWarning(self, warning):
        self.messages.append(str(warning))

    def reportError(self, error, fatalError=False):
        self.messages.append(str(error))


def describe(algorithm):
    return [
        dict(key=p.name(), label=p.description(), type=p.type(),
             optional=bool(p.flags() & Qgis.ProcessingParameterFlag.Optional),
             output=p.isDestination(), default=p.defaultValue())
        for p in algorithm.parameterDefinitions()
    ]


def run(request):
    import processing
    from processing.core.Processing import Processing
    from grid_isolines.provider import GridIsolinesProvider

    Processing.initialize()
    registry = QgsApplication.processingRegistry()
    if registry.providerById("isoliner") is None:
        registry.addProvider(GridIsolinesProvider())
    algorithm = registry.algorithmById("isoliner:" + request["algorithm"])
    if algorithm is None:
        raise ValueError("Algorithm is absent in the installed Isoliner version")
    if request["algorithm"] == "lineament_demo" and not algorithm.parameterDefinition("EXTENT"):
        raise ValueError("Update Isoliner for QGIS to 5.13.67 or later")
    schema = describe(algorithm)
    if request["params"] is None:
        return {"schema": schema}
    directory = Path(request["directory"])
    params = request["params"]
    if request["algorithm"].startswith("lineament_") and not algorithm.parameterDefinition("MASK"):
        if params.get("MASK") or params.get("OSM_MASK") or params.get("EXCLUDED"):
            raise ValueError("Update Isoliner for QGIS for road filtering / Обновите Изолайнер в QGIS для исключения дорог")
        for key in ("MASK", "OSM_MASK", "MASK_WIDTH", "MASK_ANGLE", "MASK_COVER", "EXCLUDED"):
            params.pop(key, None)
    if request["algorithm"].startswith("lineament_") and not algorithm.parameterDefinition("AREA_MASK"):
        defaults = {'FORM': 0, 'LEVELS': 1, 'PERSIST': 0, 'WINDOW': 0, 'VALID_PCT': 50, 'AZIMUTH': 0, 'HALF_ANGLE': 90, 'MIN_AXIS': 0.35, 'EDGE_PCT': 90}
        for key in list(params):
            if key in defaults and params[key] == defaults[key]:
                params.pop(key)
        if params.keys() & {'HALF_ANGLE', 'VALID_PCT', 'LEVELS', 'WINDOW', 'AZIMUTH', 'AXES', 'AREA_MASK', 'FORM', 'COVERAGE', 'GRAD', 'PERSIST', 'ELONG', 'CROSS', 'BOUNDARIES', 'EDGE_PCT', 'ROSES', 'MIN_AXIS'}:
            raise ValueError("Update Isoliner in QGIS for local analysis / Обновите Изолайнер в QGIS для локального анализа")
        if request["algorithm"] == "lineament_rose":
            params.pop("CELL", None)
    # SGS always writes a probability grid when the user supplies a threshold.
    if request["algorithm"] == "sgsim" and params.get("THRESHOLD") not in (None, "") and not params.get("OUT_PROB"):
        params["OUT_PROB"] = "TEMPORARY_OUTPUT" if request.get("form") else True
    definitions = {p.name(): p for p in algorithm.parameterDefinitions()}
    # Old providers can run the original workflow with untouched form defaults.
    # An explicitly requested unsupported feature must identify the missing key.
    lineament_defaults = {
        "lineament_extract": {
            "NATURAL": None, "WORK_CRS": None, "KIND_FIELD": None, "REJECT": None,
            "SPAN": 300, "STRIDE": 30, "DEVIATION": 15, "SINUOSITY": 1.05,
            "INNER": 3, "POINT_GAP": 500, "ASPECT": 0, "REVIEW": "",
            "AUTO_SCALE": False, "LIGHT_MIN": 0,
        },
        "lineament_merge": {
            "INCLUDE": None, "CHECK_TOL": 1, "ISSUES": "", "ADDITIONAL": None,
            "STRICT": False, "DUP_WIDTH": 0, "DUP_PCT": 90, "DUPLICATES": "", "LINKS": "",
        },
    }
    for key, default in lineament_defaults.get(request["algorithm"], {}).items():
        if key not in definitions and key in params:
            if params[key] in (None, "", [], default):
                del params[key]
            else:
                raise ValueError(f"{key}: Update Isoliner in QGIS / Обновите Изолайнер в QGIS")
    if request["algorithm"].startswith("lineament_"):
        for key, default in (("BAND2", 1), ("RING_STEP", 1000), ("WEAK_PCT", 100), ("OBSERVED", False)):
            if key not in definitions and params.get(key) == default:
                params.pop(key)
        if (params.keys() - definitions.keys()) & {"SECOND", "SECOND_LINES", "STATS", "ZONES",
                "TURN", "CLASSES", "IMPACT", "TOPOLOGY", "CENTRES", "RADII", "MAGNETIC",
                "GRAVITY", "RANK", "PREVIOUS", "STABILITY", "BAND2", "RING_STEP", "WEAK_PCT", "OBSERVED"}:
            raise ValueError("Update Isoliner in QGIS / Обновите Изолайнер в QGIS")
    unknown = sorted(params.keys() - definitions.keys())
    if unknown:
        raise ValueError("Unknown parameters: " + ", ".join(unknown))
    project = QgsProject.instance()
    context = QgsProcessingContext()
    context.setProject(project)
    context.setTemporaryFolder(str(directory))
    feedback = Feedback()
    is_manifest = request["algorithm"] == "model_manifest"
    is_topobase = request["algorithm"] == "topobase_download"
    if is_manifest:
        project_path = request.get("project")
        if project_path and not project.read(project_path.strip()):
            raise ValueError("Unable to open the QGIS project")
        specified = params.get("LAYERS", [])
        if request.get("file_form") and isinstance(specified, str):
            specified = [s.strip() for s in specified.replace(";", "\n").splitlines() if s.strip()]
        if isinstance(specified, str):
            specified = [specified]
        if not isinstance(specified, list) or not all(isinstance(item, str) for item in specified):
            raise ValueError("LAYERS must be a list of layer references")
        layer_ids = []
        for item in specified:
            layer = QgsProcessingUtils.mapLayerFromString(item, context)
            if layer is None:
                raise ValueError("Unable to open model layer: " + item)
            if project.mapLayer(layer.id()) is None:
                layer = context.takeResultLayer(layer.id()) or layer
                project.addMapLayer(layer)
            layer_ids.append(layer.id())
        if layer_ids:
            params["LAYERS"] = layer_ids
    destinations = set()
    folders = set()
    for key, parameter in definitions.items():
        if not parameter.isDestination():
            if request.get("file_form") and isinstance(params.get(key), str):
                text = params[key].strip()
                if not text:
                    params.pop(key)
                elif parameter.type() == "multilayer" or (
                    parameter.type() == "field" and parameter.allowMultiple()
                ):
                    params[key] = [s.strip() for s in text.replace(";", "\n").splitlines() if s.strip()]
            continue
        default_output = ((not request.get("form") and request["algorithm"] != "categorical_indicator")
                          or not parameter.flags() & Qgis.ProcessingParameterFlag.Optional
                          or parameter.createByDefault())
        requested = params.get(key, default_output)
        if request.get("form") and isinstance(requested, str):
            requested = requested.strip()
            if requested == "TEMPORARY_OUTPUT":
                requested = True
            elif not requested:
                requested = False
            else:
                target = Path(requested).expanduser()
                # The desktop folder picker supplies an existing parent. Never
                # write predictable layer names over the user's existing files.
                if (isinstance(parameter, QgsProcessingParameterFolderDestination)
                        and target.is_absolute() and target.is_dir()):
                    child = Path(tempfile.mkdtemp(prefix="Isoliner-", dir=target))
                    folders.add(child.resolve())
                    params[key] = str(child)
                    continue
                if not target.is_absolute() or target.exists() or target in destinations:
                    raise ValueError(f"{key}: select a new absolute output path: {target}")
                target.parent.mkdir(parents=True, exist_ok=True)
                destinations.add(target.resolve())
                if isinstance(parameter, QgsProcessingParameterFolderDestination):
                    target.mkdir()
                    folders.add(target.resolve())
                params[key] = str(target)
                continue
        if requested is False or requested is None:
            if not parameter.flags() & Qgis.ProcessingParameterFlag.Optional:
                raise ValueError("Required output: " + key)
            params.pop(key, None)
            continue
        if requested is not True:
            raise ValueError("Use true or false for output " + key)
        if isinstance(parameter, QgsProcessingParameterFolderDestination):
            folder = directory / key
            folder.mkdir(exist_ok=True)
            params[key] = str(folder)
        elif is_topobase and parameter.type() == "sink":
            # Materialize the completed layer after Processing returns.
            params[key] = "memory:" + key
        else:
            generated = parameter.generateTemporaryDestination(context)
            suffix = Path(generated).suffix
            if not suffix:
                suffix = ".gpkg" if parameter.type() in ("sink", "vectorDestination") else ".tif"
            params[key] = str(directory / (key + suffix))
    result = processing.run(algorithm, params, context=context, feedback=feedback)
    outputs = []
    if is_manifest and params.get("WRITE", True):
        saved = directory / "model-with-manifest.qgz"
        if not project.write(str(saved)):
            raise ValueError("Unable to save the model project copy")
        outputs.append(dict(key="PROJECT", path=str(saved), importable=False,
                            reason="QGIS project containing the model manifest"))
    for key, value in result.items():
        if not isinstance(value, (str, QgsMapLayer)):
            continue
        candidates = []
        if isinstance(value, str) and not Path(value.split("|", 1)[0]).exists():
            layer = context.getMapLayer(value)
            if layer is not None:
                value = layer
        if isinstance(value, QgsMapLayer):
            if is_topobase and isinstance(value, QgsVectorLayer) and value.providerType() == "memory":
                path = directory / (key + ".gpkg")
                options = QgsVectorFileWriter.SaveVectorOptions()
                options.driverName = "GPKG"
                error, message, *_ = QgsVectorFileWriter.writeAsVectorFormatV3(
                    value, str(path), context.transformContext(), options)
                if error != QgsVectorFileWriter.NoError:
                    raise ValueError(f"{key}: {message}")
                candidates.append(path)
            else:
                candidates.append(Path(value.source().split("|", 1)[0]))
        else:
            path = Path(value.split("|", 1)[0])
            if path.is_dir():
                candidates.extend(sorted(p for p in path.iterdir() if p.is_file()))
            else:
                candidates.append(path)
        for path in candidates:
            if not path.is_file():
                continue
            path = path.resolve()
            requested_path = Path(params.get(key)) if isinstance(params.get(key), str) else None
            if not (path.is_relative_to(directory.resolve()) or requested_path in destinations
                    or path.parent in folders):
                continue
            engineering_section = False
            importable = False
            reason = "file output"
            if path.suffix.lower() in (".tif", ".tiff", ".gpkg", ".geojson", ".shp"):
                layer = (QgsRasterLayer(str(path), key) if path.suffix.lower() in (".tif", ".tiff")
                         else QgsVectorLayer(str(path), key, "ogr"))
                crs = layer.crs()
                # Only the host can confirm that the active map uses local metres.
                if not layer.isValid():
                    reason = "file could not be opened as a map layer"
                elif (request["algorithm"] == "section_unproject" and key == "OUTPUT"
                      and path.suffix.lower() == ".gpkg" and crs.isValid()
                      and crs.toWkt().startswith('LOCAL_CS["Engineering (local metres)",')
                      and crs.mapUnits() == Qgis.DistanceUnit.Meters
                      and QgsWkbTypes.hasZ(layer.wkbType())
                      and not QgsWkbTypes.hasM(layer.wkbType())):
                    engineering_section = True
                    reason = "automatic import requires an engineering map in RustGIS 0.13 or later"
                elif not crs.isValid() or not crs.authid().startswith("EPSG:"):
                    reason = "layer has no EPSG coordinate system"
                elif isinstance(layer, QgsVectorLayer) and (QgsWkbTypes.hasZ(layer.wkbType()) or QgsWkbTypes.hasM(layer.wkbType())):
                    reason = "source file retains Z/M coordinates"
                else:
                    reason = None
                    importable = True
            label = definitions[key].description() if key in definitions else key
            outputs.append(dict(key=key, label=label, path=str(path), importable=importable, reason=reason))
            if engineering_section:
                outputs[-1]["engineering_section"] = True
    values = {key: value for key, value in result.items()
              if isinstance(value, (int, float)) and math.isfinite(value)}
    result = dict(outputs=outputs, values=values, messages=feedback.messages)
    if request.get("show_sections"):
        from section_vectors import section_vectors
        try:
            definition = (params.get("OUTPUT_DEF") if request["algorithm"] == "section_along_line"
                          else params.get("LINE_DEF"))
            result["section_vectors"] = section_vectors(outputs, directory, definition)
        except Exception as error:
            feedback.pushWarning(f"4.02: {error}")
    return result


def main():
    req_path, response = map(Path, sys.argv[1:3])
    request = json.loads(req_path.read_text(encoding="utf-8"))
    sys.path.insert(0, os.path.join(os.environ["QGIS_PREFIX_PATH"], "python", "plugins"))
    sys.path.insert(0, request["plugin_parent"])
    app = QgsApplication([], False, str(Path(request["directory"]) / "profile"))
    app.initQgis()
    try:
        with contextlib.redirect_stdout(sys.stderr):
            result = run(request)
    except Exception as error:
        traceback.print_exc()
        result = {"error": str(error)}
    response.write_text(json.dumps(result, ensure_ascii=False, default=str), encoding="utf-8")
    # Flush the handoff before the headless QGIS process releases its providers.
    sys.stdout.flush()
    sys.stderr.flush()
    os._exit(0)


if __name__ == "__main__":
    main()
