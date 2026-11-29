use super::{coord, feature, num_list};
use roxmltree::Node;
use serde_json::{Value, json};
use std::f64::consts::TAU;

pub(super) fn geometry(
    node: Node<'_, '_>,
    north: bool,
    k: f64,
    sag: f64,
    warnings: &mut Vec<String>,
) -> Result<Vec<Vec<f64>>, String> {
    let mut result = Vec::new();
    for seg in node.children().filter(Node::is_element) {
        let vertex = |tag: &str| -> Result<Vec<f64>, String> {
            let n = seg
                .children()
                .find(|n| n.has_tag_name(tag))
                .ok_or_else(|| format!("Missing {tag} in {}", seg.tag_name().name()))?;
            coord(&num_list(n.text().unwrap_or(""))?, north, k)
        };
        let start = vertex("Start")?;
        let end = vertex("End")?;
        let mut points = vec![start.clone()];
        match seg.tag_name().name() {
            "Curve" if seg.children().any(|n| n.has_tag_name("Center")) => {
                let c = vertex("Center")?;
                let angle = |p: &[f64]| (p[1] - c[1]).atan2(p[0] - c[0]);
                let r = ((start[0] - c[0]).hypot(start[1] - c[1])
                    + (end[0] - c[0]).hypot(end[1] - c[1]))
                    / 2.;
                if r <= 0. {
                    return Err("Invalid arc radius".into());
                }
                let sign = if matches!(
                    seg.attribute("rot")
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str(),
                    "ccw" | "counterclockwise"
                ) {
                    1.
                } else {
                    -1.
                };
                let mut sweep = (sign * (angle(&end) - angle(&start))).rem_euclid(TAU);
                if sweep < 1e-12 {
                    sweep = TAU;
                }
                let step = 4. * ((sag / (2. * r)).min(1.).sqrt()).asin();
                let count = (sweep / step).ceil().max(1.);
                if count > 1_000_000. {
                    return Err("Arc exceeds one million segments; increase sagitta".into());
                }
                for i in 1..count as usize {
                    let a = angle(&start) + sign * sweep * i as f64 / count;
                    points.push(vec![c[0] + r * a.cos(), c[1] + r * a.sin()]);
                }
            }
            "IrregularLine" => {
                for list in seg
                    .children()
                    .filter(|n| n.has_tag_name("PntList2D") || n.has_tag_name("PntList3D"))
                {
                    let dim = if list.has_tag_name("PntList3D") { 3 } else { 2 };
                    let nums = num_list(list.text().unwrap_or(""))?;
                    if nums.len() % dim != 0 {
                        return Err("Incomplete coordinate list".into());
                    }
                    for v in nums.chunks_exact(dim) {
                        points.push(coord(v, north, k)?);
                    }
                }
            }
            "Spiral" | "Curve" => {
                warnings.push(format!("{} represented by a chord", seg.tag_name().name()))
            }
            "Line" => {}
            other => return Err(format!("Unsupported CoordGeom segment: {other}")),
        }
        points.push(end);
        for p in points {
            if result.last() != Some(&p) {
                result.push(p)
            }
        }
    }
    Ok(result)
}
fn locate(axis: &[Vec<f64>], distance: f64, offset: f64, z: f64) -> Result<Value, String> {
    let mut remaining = distance.max(0.);
    let mut last = None;
    for seg in axis.windows(2) {
        let (a, b) = (&seg[0], &seg[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len == 0. {
            continue;
        }
        let t = remaining.min(len) / len;
        let xy = json!([
            a[0] + t * dx + offset * dy / len,
            a[1] + t * dy - offset * dx / len,
            z
        ]);
        if remaining <= len {
            return Ok(xy);
        }
        remaining -= len;
        last = Some(xy);
    }
    last.ok_or_else(|| "Zero length alignment".into())
}
pub(super) fn read(
    root: Node<'_, '_>,
    north: bool,
    k: f64,
    sag: f64,
    warnings: &mut Vec<String>,
) -> Result<Vec<(&'static str, Vec<Value>)>, String> {
    let (mut axes, mut profiles, mut sections) = (Vec::new(), Vec::new(), Vec::new());
    for al in root.descendants().filter(|n| n.has_tag_name("Alignment")) {
        let name = al.attribute("name").unwrap_or("");
        let start = al
            .attribute("staStart")
            .unwrap_or("0")
            .parse::<f64>()
            .map_err(|e| e.to_string())?
            * k;
        let geom = al
            .children()
            .find(|n| n.has_tag_name("CoordGeom"))
            .ok_or("Missing alignment geometry")?;
        let axis = geometry(geom, north, k, sag, warnings)?;
        if axis.len() < 2 {
            return Err(format!("Empty alignment {name}"));
        }
        axes.push(feature(
            "LineString",
            json!(axis),
            json!({"name":name,"sta_start":start}),
        ));
        for profile in al
            .descendants()
            .filter(|n| n.has_tag_name("ProfAlign") || n.has_tag_name("ProfSurf"))
        {
            let mut line = Vec::new();
            let mut stations = Vec::new();
            for p in profile
                .children()
                .filter(|n| n.has_tag_name("PVI") || n.has_tag_name("PntList2D"))
            {
                let vals = num_list(p.text().unwrap_or(""))?;
                if vals.len() % 2 != 0 {
                    return Err("Invalid profile pairs".into());
                }
                for pair in vals.chunks_exact(2) {
                    let sta = pair[0] * k;
                    stations.push(sta);
                    line.push(locate(&axis, sta - start, 0., pair[1] * k)?);
                }
            }
            if line.len() >= 2 {
                profiles.push(feature(
                    "LineString",
                    json!(line),
                    json!({"alignment":name,"name":profile.attribute("name"),"stations":stations}),
                ));
            }
        }
        for sec in al.descendants().filter(|n| n.has_tag_name("CrossSect")) {
            let sta = sec
                .attribute("sta")
                .ok_or("Missing cross-section station")?
                .parse::<f64>()
                .map_err(|e| e.to_string())?
                * k;
            for surf in sec.children().filter(|n| n.has_tag_name("CrossSectSurf")) {
                let mut line = Vec::new();
                let mut offsets = Vec::new();
                for p in surf.children().filter(|n| n.has_tag_name("CrossSectPnt")) {
                    let v = num_list(p.text().unwrap_or(""))?;
                    if v.len() != 2 {
                        return Err("Invalid cross-section point".into());
                    }
                    offsets.push(v[0] * k);
                    line.push(locate(&axis, sta - start, v[0] * k, v[1] * k)?);
                }
                if line.len() >= 2 {
                    sections.push(feature("LineString",json!(line),json!({"alignment":name,"name":sec.attribute("name"),"surface":surf.attribute("name"),"station":sta,"offsets":offsets})));
                }
            }
        }
    }
    Ok(vec![
        ("Alignments", axes),
        ("Profiles", profiles),
        ("Cross sections", sections),
    ])
}
