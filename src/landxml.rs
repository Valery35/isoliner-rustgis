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
fn feature(kind: &str, c: Value, properties: Value) -> Value {
    json!({"type":"Feature","geometry":{"type":kind,"coordinates":c},"properties":properties})
}
fn parse(
    text: &str,
    north_first: bool,
    fallback: &str,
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
        if line
            .descendants()
            .any(|n| n.has_tag_name("Curve") || n.has_tag_name("Spiral"))
        {
            return Err("Curved plan features require tessellation".into());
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
    let skipped = ["Alignments", "Parcels", "PipeNetworks"]
        .iter()
        .filter(|tag| nodes().any(|n| n.has_tag_name(**tag)))
        .map(|s| s.to_string())
        .collect();
    Ok((
        vec![
            ("CgPoints", points),
            ("TIN", faces),
            ("TIN vertices", tin_points),
            ("Plan features and breaklines", lines),
        ],
        crs,
        skipped,
    ))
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
    if features.is_empty() {
        return Err("Empty survey layer".into());
    }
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
                        "Пропущены разделы"
                    } else {
                        "Skipped sections"
                    },
                    skipped.join(", ")
                ))
            }
        }
        "landxml-write" => {
            let layer = p["input"].as_str().ok_or("Choose a survey point layer")?;
            let crs = p["crs"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or("Specify projected metric EPSG code")?;
            let fc = host.call("host.features", json!({"layer":layer,"crs":crs}))?;
            let xml = point_xml(&fc)?;
            let dir = crate::raster_cmd::run_dir(id)?;
            let file = dir.join("survey.xml");
            fs::write(&file, xml).map_err(|e| e.to_string())?;
            messages.push(file.display().to_string());
        }
        "landxml-demo" => {
            let dir = crate::raster_cmd::run_dir(id)?;
            let variant = p["variant"].as_str().unwrap_or("all");
            for &(name, content) in DEMOS
                .iter()
                .filter(|(n, _)| variant == "all" || *n == variant)
            {
                let file = dir.join(name);
                fs::write(&file, content).map_err(|e| e.to_string())?;
                messages.push(file.display().to_string());
            }
            if messages.is_empty() {
                return Err("Unknown LandXML example".into());
            }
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
            let (layers, crs, _) = parse(text, !name.contains("east_first"), "EPSG:32640").unwrap();
            let pts = &layers[0].1;
            if pts.is_empty() {
                continue;
            }
            let fc = json!({"features":pts,"crs":{"properties":{"name":crs}}});
            let xml = point_xml(&fc).unwrap();
            let (back, _, _) = parse(&xml, true, "").unwrap();
            assert_eq!(pts.len(), back[0].1.len());
            assert_eq!(pts[0]["geometry"], back[0].1[0]["geometry"]);
        }
    }
}
