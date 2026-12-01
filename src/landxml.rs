mod alignments;
mod writer;
use roxmltree::Document;
use rustgis_kit::{Call, Lang};
use serde_json::{Value, json};
use std::fs;

fn num_list(s: &str) -> Result<Vec<f64>, String> {
    s.split_whitespace()
        .map(|v| {
            v.parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(|| format!("Invalid coordinate: {v}"))
        })
        .collect()
}
fn coord(nums: &[f64], north_first: bool, k: f64) -> Result<Vec<f64>, String> {
    if !(2..=3).contains(&nums.len()) {
        return Err("LandXML coordinate must contain two or three values".into());
    }
    let mut p = nums.iter().map(|x| x * k).collect::<Vec<_>>();
    if north_first {
        p.swap(0, 1);
    }
    Ok(p)
}
fn feature(kind: &str, c: Value, mut properties: Value) -> Value {
    let coords = match kind {
        "LineString" => c.as_array(),
        "Polygon" => c.get(0).and_then(Value::as_array),
        _ => None,
    };
    if let Some(coords) = coords {
        let zs = coords
            .iter()
            .map(|p| p.get(2).and_then(Value::as_f64))
            .collect::<Vec<_>>();
        if zs.iter().any(Option::is_some) {
            properties["landxml_z"] = json!(json!(zs).to_string());
        }
    }
    for key in ["stations", "offsets"] {
        if properties[key].is_array() {
            properties[key] = json!(properties[key].to_string());
        }
    }

    json!({"type":"Feature","geometry":{"type":kind,"coordinates":c},"properties":properties})
}
fn parse(
    text: &str,
    north_first: bool,
    fallback: &str,
    sag: f64,
) -> Result<(Vec<(&'static str, Vec<Value>)>, String, Vec<String>), String> {
    let xml = Document::parse(text).map_err(|e| e.to_string())?;
    if !xml.root_element().has_tag_name("LandXML") {
        return Err("Expected LandXML".into());
    }
    let nodes = || xml.descendants().filter(|n| n.is_element());
    let unit = nodes()
        .find_map(|n| n.attribute("linearUnit"))
        .unwrap_or("meter");
    let k = match unit {
        "meter" => 1.,
        "foot" => 0.3048,
        "USSurveyFoot" | "USSurveyFeet" => 1200. / 3937.,
        "millimeter" => 0.001,
        "centimeter" => 0.01,
        "kilometer" => 1000.,
        _ => return Err(format!("Unsupported unit: {unit}")),
    };
    let crs = nodes()
        .find(|n| n.has_tag_name("CoordinateSystem"))
        .and_then(|n| n.attribute("epsgCode"))
        .map(|n| format!("EPSG:{n}"))
        .unwrap_or_else(|| fallback.to_string());
    if crs.trim().is_empty() {
        return Err("Specify the source EPSG code".into());
    }
    if !sag.is_finite() || sag <= 0. {
        return Err("Sagitta must be positive".into());
    }
    let mut warnings = Vec::new();
    let mut points = Vec::new();
    let mut faces = Vec::new();
    for n in nodes().filter(|n| {
        n.has_tag_name("CgPoint")
            && n.parent_element()
                .is_some_and(|p| p.has_tag_name("CgPoints"))
    }) {
        let p = coord(&num_list(n.text().unwrap_or(""))?, north_first, k)?;
        points.push(feature("Point",json!(p),json!({"name":n.attribute("name"),"code":n.attribute("code"),"desc":n.attribute("desc"),"z":p.get(2)})));
    }
    let mut lines = Vec::new();
    let mut tin_points = Vec::new();
    for line in nodes().filter(|n| n.has_tag_name("PlanFeature") || n.has_tag_name("Breakline")) {
        if let Some(geom) = line.children().find(|n| n.has_tag_name("CoordGeom")) {
            let coords = alignments::geometry(geom, north_first, k, sag, &mut warnings)?;
            if coords.len() >= 2 {
                lines.push(feature("LineString",json!(coords),json!({"name":line.attribute("name"),"desc":line.attribute("desc"),"kind":line.tag_name().name()})));
            }
            continue;
        }
        let mut coordinates = Vec::new();
        for el in line.descendants().filter(|n| n.is_element()) {
            let tag = el.tag_name().name();
            if !matches!(tag, "Start" | "End" | "PntList3D" | "PntList2D") {
                continue;
            }
            let values = num_list(el.text().unwrap_or(""))?;
            let dims = match tag {
                "PntList3D" => 3,
                "PntList2D" => 2,
                _ => values.len(),
            };
            if !(2..=3).contains(&dims) || values.len() % dims != 0 {
                return Err("Invalid line coordinates".into());
            }
            for vertex in values.chunks_exact(dims) {
                let p = coord(vertex, north_first, k)?;
                if coordinates.last() != Some(&p) {
                    coordinates.push(p);
                }
            }
        }
        if coordinates.len() >= 2 {
            lines.push(feature("LineString",json!(coordinates),json!({"name":line.attribute("name"),"desc":line.attribute("desc"),"kind":line.tag_name().name()})));
        }
    }
    for surf in nodes().filter(|n| n.has_tag_name("Surface")) {
        let mut vertices = std::collections::HashMap::new();
        for n in surf.descendants().filter(|n| {
            n.has_tag_name("P") && n.parent_element().is_some_and(|p| p.has_tag_name("Pnts"))
        }) {
            let id = n.attribute("id").ok_or("Missing vertex id")?;
            let xyz = coord(&num_list(n.text().unwrap_or(""))?, north_first, k)?;
            tin_points.push(feature(
                "Point",
                json!(xyz),
                json!({"vertex_id":id,"surface":surf.attribute("name"),"z":xyz.get(2)}),
            ));
            if vertices.insert(id, xyz).is_some() {
                return Err(format!("Duplicate vertex {id}"));
            }
        }
        for f in surf
            .descendants()
            .filter(|n| n.has_tag_name("F") && n.attribute("i") != Some("1"))
        {
            let mut ring = f
                .text()
                .unwrap_or("")
                .split_whitespace()
                .map(|id| {
                    vertices
                        .get(id)
                        .cloned()
                        .ok_or_else(|| format!("Unknown TIN vertex {id}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            if ring.len() != 3 {
                return Err("Expected triangular face".into());
            }
            ring.push(ring[0].clone());
            faces.push(feature(
                "Polygon",
                json!([ring]),
                json!({"surface":surf.attribute("name")}),
            ));
        }
    }
    let skipped = ["Parcels", "PipeNetworks"]
        .iter()
        .filter(|tag| nodes().any(|n| n.has_tag_name(**tag)))
        .map(|s| s.to_string())
        .collect::<Vec<String>>();
    let mut layers = vec![
        ("CgPoints", points),
        ("TIN", faces),
        ("TIN vertices", tin_points),
        ("Plan features and breaklines", lines),
    ];
    layers.extend(alignments::read(
        xml.root_element(),
        north_first,
        k,
        sag,
        &mut warnings,
    )?);
    warnings.extend(skipped);
    Ok((layers, crs, warnings))
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn point_xml(fc: &Value) -> Result<String, String> {
    let features = fc["features"]
        .as_array()
        .ok_or("Invalid feature collection")?;

    let crs = fc
        .pointer("/crs/properties/name")
        .and_then(Value::as_str)
        .unwrap_or("EPSG:4326");
    let epsg = crs
        .rsplit(':')
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or("Expected EPSG code")?;
    if epsg == 4326 || epsg == 4269 {
        return Err("Select a projected CRS in metres".into());
    }
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" version=\"1.2\"><Units><Metric linearUnit=\"meter\"/></Units><CoordinateSystem epsgCode=\"{epsg}\"/><CgPoints>\n"
    );
    for (i, f) in features.iter().enumerate() {
        let g = &f["geometry"];
        if g["type"] != "Point" {
            return Err("Expected point geometry".into());
        }
        let p = g["coordinates"]
            .as_array()
            .ok_or("Missing point coordinates")?;
        let x = p.first().and_then(Value::as_f64).ok_or("Missing X")?;
        let y = p.get(1).and_then(Value::as_f64).ok_or("Missing Y")?;
        let a = &f["properties"];
        let name = a["name"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| (i + 1).to_string());
        let z = p
            .get(2)
            .and_then(Value::as_f64)
            .or_else(|| a["z"].as_f64())
            .map(|z| format!(" {z}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "<CgPoint name=\"{}\" code=\"{}\" desc=\"{}\">{y} {x}{z}</CgPoint>\n",
            escape(&name),
            escape(a["code"].as_str().unwrap_or("")),
            escape(a["desc"].as_str().unwrap_or(""))
        ));
    }
    out.push_str("</CgPoints></LandXML>\n");
    Ok(out)
}
const DEMOS: &[(&str, &str)] = &[
    (
        "landxml_base.xml",
        include_str!("../data/landxml/landxml_base.xml"),
    ),
    (
        "landxml_breaklines.xml",
        include_str!("../data/landxml/landxml_breaklines.xml"),
    ),
    (
        "landxml_east_first.xml",
        include_str!("../data/landxml/landxml_east_first.xml"),
    ),
    (
        "landxml_imperial.xml",
        include_str!("../data/landxml/landxml_imperial.xml"),
    ),
    (
        "landxml_no_crs.xml",
        include_str!("../data/landxml/landxml_no_crs.xml"),
    ),
    (
        "landxml_no_units.xml",
        include_str!("../data/landxml/landxml_no_units.xml"),
    ),
    (
        "landxml_plain_align.xml",
        include_str!("../data/landxml/landxml_plain_align.xml"),
    ),
    (
        "landxml_points_only.xml",
        include_str!("../data/landxml/landxml_points_only.xml"),
    ),
    (
        "landxml_spiral.xml",
        include_str!("../data/landxml/landxml_spiral.xml"),
    ),
    (
        "landxml_survey_points.xml",
        include_str!("../data/landxml/landxml_survey_points.xml"),
    ),
];
pub fn run(host: &mut dyn Call, id: &str, p: &Value, lang: Lang) -> Result<Value, String> {
    let mut messages = Vec::new();
    match id {
        "landxml-read" => {
            let path = p["file"].as_str().ok_or("Choose a LandXML file")?;
            let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
            let (layers, crs, skipped) = parse(
                &text,
                p["north_first"].as_bool().unwrap_or(true),
                p["crs"].as_str().unwrap_or(""),
                p["sagitta"].as_f64().unwrap_or(0.05),
            )?;
            if layers.iter().all(|(_, fs)| fs.is_empty()) {
                return Err(format!(
                    "No supported geometry. Sections: {}",
                    skipped.join(", ")
                ));
            }
            for (name, fs) in layers.into_iter().filter(|(_, fs)| !fs.is_empty()) {
                messages.push(format!("{name}: {}", fs.len()));
                host.call("host.addLayer",json!({"name":name,"geojson":{"type":"FeatureCollection","crs":{"type":"name","properties":{"name":crs}},"features":fs}}))?;
            }
            if !skipped.is_empty() {
                messages.push(format!(
                    "{}: {}",
                    if matches!(lang, Lang::Ru) {
                        "Примечания импорта"
                    } else {
                        "Import notes"
                    },
                    skipped.join(", ")
                ))
            }
        }
        "landxml-write" => {
            let crs = p["crs"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or("Specify projected metric EPSG code")?;
            let mut layers = Vec::new();
            for key in [
                "input",
                "lines",
                "faces",
                "axes",
                "profiles",
                "cross",
                "tin_points",
            ] {
                let features = if let Some(layer) = p[key].as_str().filter(|s| !s.trim().is_empty())
                {
                    let mut fc = host.call("host.features", json!({"layer":layer,"crs":crs}))?;
                    fc["features"]
                        .take()
                        .as_array()
                        .ok_or("Invalid feature collection")?
                        .clone()
                } else {
                    vec![]
                };
                layers.push(features);
            }
            if layers.iter().all(Vec::is_empty) {
                return Err("Select at least one nonempty layer".into());
            }
            let fc = json!({"features":layers[0],"crs":{"properties":{"name":crs}}});
            let mut xml = point_xml(&fc)?;
            xml.truncate(xml.rfind("</LandXML>").ok_or("Invalid LandXML output")?);
            if layers[0].is_empty() {
                xml = xml.replace("<CgPoints>\n</CgPoints>", "");
            }
            xml.push_str(&writer::sections(
                &layers[1], &layers[2], &layers[6], &layers[3], &layers[4], &layers[5],
            )?);
            xml.push_str("</LandXML>\n");
            let dir = crate::raster_cmd::run_dir(id)?;
            let file = dir.join("survey.xml");
            fs::write(&file, xml).map_err(|e| e.to_string())?;
            messages.push(file.display().to_string());
        }
        "landxml-demo" => {
            let dir = crate::raster_cmd::run_dir(id)?;
            let variants = p["variants"].as_str().or(p["variant"].as_str()).unwrap_or("all");
            let selection: Vec<_> = variants.split([';', ',', '\n']).map(str::trim).filter(|v| !v.is_empty()).collect();
            let matches = |name: &str, value: &str| name == value || name.strip_prefix("landxml_").and_then(|n| n.strip_suffix(".xml")) == Some(value);
            for &value in &selection {
                if value != "all" && !DEMOS.iter().any(|(name,_)| matches(name,value)) { return Err(format!("Unknown LandXML example: {value}")); }
            }
            let folder = crate::output::destination(p, "folder").unwrap_or_else(|| dir.clone());
            let mut staged = Vec::new();
            for &(name, content) in DEMOS {
                if selection.is_empty() || selection.contains(&"all") || selection.iter().any(|v| matches(name,v)) {
                    let source = dir.join(name);
                    fs::write(&source, content).map_err(|e| e.to_string())?;
                    staged.push((source, folder.join(name)));
                }
            }
            if folder != dir {
                let copies: Vec<_> = staged.iter().map(|(s,t)| (s.as_path(),t.as_path())).collect();
                crate::output::publish(&copies)?;
            }
            messages.extend(staged.iter().map(|(_,target)| target.display().to_string()));
        }
        _ => return Err("Unknown LandXML command".into()),
    }
    Ok(json!({"report":messages.join("\n"),"messages":messages}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_variants_and_point_roundtrip() {
        for (name, text) in DEMOS {
            let (layers, crs, _) =
                parse(text, !name.contains("east_first"), "EPSG:32640", 0.05).unwrap();
            let pts = &layers[0].1;
            if pts.is_empty() {
                continue;
            }
            let fc = json!({"features":pts,"crs":{"properties":{"name":crs}}});
            let mut xml = point_xml(&fc).unwrap();
            xml.truncate(xml.find("</LandXML>").unwrap());
            xml.push_str(
                &writer::sections(
                    &layers[3].1,
                    &layers[1].1,
                    &layers[2].1,
                    &layers[4].1,
                    &layers[5].1,
                    &layers[6].1,
                )
                .unwrap(),
            );
            xml.push_str("</LandXML>");
            let (back, _, _) = parse(&xml, true, "", 0.05).unwrap();
            assert_eq!(
                layers[2].1.len(),
                back[2].1.len(),
                "{name}: TIN vertex count"
            );
            for idx in [1, 3, 4, 5, 6] {
                assert_eq!(layers[idx].1.len(), back[idx].1.len(), "{name} layer {idx}");
                for (a, b) in layers[idx].1.iter().zip(&back[idx].1) {
                    assert_eq!(a["geometry"], b["geometry"], "{name} layer {idx}");
                }
            }
            assert_eq!(pts.len(), back[0].1.len());
            assert_eq!(pts[0]["geometry"], back[0].1[0]["geometry"]);
        }
    }
}
