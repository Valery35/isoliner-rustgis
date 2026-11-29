use super::escape;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

fn xyz(p: &Value) -> Result<Vec<f64>, String> {
    let p = p.as_array().ok_or("Missing coordinates")?;
    if !(2..=3).contains(&p.len()) {
        return Err("Expected XY or XYZ".into());
    }
    p.iter()
        .map(|v| {
            v.as_f64()
                .filter(|v| v.is_finite())
                .ok_or_else(|| "Invalid ordinate".into())
        })
        .collect()
}
fn ne(v: &[f64]) -> String {
    let mut s = format!("{} {}", v[1], v[0]);
    if let Some(z) = v.get(2) {
        s.push_str(&format!(" {z}"));
    }
    s
}
fn coords(f: &Value, kind: &str) -> Result<Vec<Vec<f64>>, String> {
    let g = &f["geometry"];
    if g["type"] != kind {
        return Err(format!("Expected {kind}"));
    }
    let mut c = g["coordinates"].as_array().ok_or("Missing coordinates")?;
    if kind == "Polygon" {
        if c.len() != 1 {
            return Err("TIN face must have one ring".into());
        }
        c = c[0].as_array().ok_or("Missing ring")?;
    }
    let mut out = c.iter().map(xyz).collect::<Result<Vec<_>, _>>()?;
    if let Some(raw) = f["properties"]["landxml_z"].as_str() {
        let zs: Vec<Option<f64>> = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if zs.len() == out.len() {
            for (pt, z) in out.iter_mut().zip(zs) {
                if pt.len() == 2
                    && let Some(z) = z
                {
                    pt.push(z);
                }
            }
        }
    }
    if out.len() < 2 {
        return Err("Insufficient vertices".into());
    }
    Ok(out)
}
fn attr(f: &Value, key: &str) -> String {
    escape(f["properties"][key].as_str().unwrap_or(""))
}
pub fn sections(
    lines: &[Value],
    faces: &[Value],
    tin_points: &[Value],
    axes: &[Value],
    profiles: &[Value],
    cross: &[Value],
) -> Result<String, String> {
    let mut out = String::new();
    if !lines.is_empty() {
        out.push_str("<PlanFeatures>");
    }
    for f in lines {
        let pts = coords(f, "LineString")?;
        out.push_str(&format!(
            "<PlanFeature name=\"{}\" desc=\"{}\"><CoordGeom>",
            attr(f, "name"),
            attr(f, "desc")
        ));
        for s in pts.windows(2) {
            out.push_str(&format!(
                "<Line><Start>{}</Start><End>{}</End></Line>",
                ne(&s[0]),
                ne(&s[1])
            ));
        }
        out.push_str("</CoordGeom></PlanFeature>");
    }
    if !lines.is_empty() {
        out.push_str("</PlanFeatures>");
    }
    let mut groups: BTreeMap<String, (Vec<&Value>, Vec<&Value>)> = BTreeMap::new();
    for f in faces {
        groups.entry(attr(f, "surface")).or_default().0.push(f);
    }
    for f in tin_points {
        groups.entry(attr(f, "surface")).or_default().1.push(f);
    }
    if !groups.is_empty() {
        out.push_str("<Surfaces>");
    }
    for (name, (fs, points)) in groups {
        let mut ids = HashMap::new();
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for f in points {
            if f["geometry"]["type"] != "Point" {
                return Err("Expected TIN point".into());
            }
            let mut pt = xyz(&f["geometry"]["coordinates"])?;
            if pt.len() == 2 {
                pt.push(
                    f["properties"]["z"]
                        .as_f64()
                        .ok_or("TIN elevation missing")?,
                );
            }
            let key = ne(&pt);
            ids.entry(key.clone()).or_insert_with(|| {
                vertices.push(key);
                vertices.len()
            });
        }
        for f in fs {
            let mut pts = coords(f, "Polygon")?;
            if pts.first() == pts.last() {
                pts.pop();
            }
            if pts.len() != 3 {
                return Err("Expected triangular face".into());
            }
            let mut tri = Vec::new();
            for p in pts {
                if p.len() != 3 {
                    return Err("TIN elevation missing".into());
                }
                let key = ne(&p);
                let id = *ids.entry(key.clone()).or_insert_with(|| {
                    vertices.push(key);
                    vertices.len()
                });
                tri.push(id);
            }
            triangles.push(tri);
        }
        out.push_str(&format!(
            "<Surface name=\"{name}\"><Definition surfType=\"TIN\"><Pnts>"
        ));
        for (i, v) in vertices.iter().enumerate() {
            out.push_str(&format!("<P id=\"{}\">{v}</P>", i + 1));
        }
        out.push_str("</Pnts>");
        if !triangles.is_empty() {
            out.push_str("<Faces>");
            for tri in triangles {
                out.push_str(&format!("<F>{} {} {}</F>", tri[0], tri[1], tri[2]));
            }
            out.push_str("</Faces>");
        }
        out.push_str("</Definition></Surface>");
    }
    if !faces.is_empty() || !tin_points.is_empty() {
        out.push_str("</Surfaces>");
    }
    if axes.is_empty() && (!profiles.is_empty() || !cross.is_empty()) {
        return Err("Profiles and cross sections require an alignment".into());
    }
    let mut used = 0;
    if !axes.is_empty() {
        out.push_str("<Alignments>");
    }
    for (i, f) in axes.iter().enumerate() {
        let a = coords(f, "LineString")?;
        let name = f["properties"]["name"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Alignment {}", i + 1));
        let start = f["properties"]["sta_start"].as_f64().unwrap_or(0.);
        let mut station = start;
        let mut heights = Vec::new();
        out.push_str(&format!(
            "<Alignment name=\"{}\" staStart=\"{start}\"><CoordGeom>",
            escape(&name)
        ));
        for s in a.windows(2) {
            heights.push((station, s[0].get(2).copied()));
            station += (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
            out.push_str(&format!(
                "<Line><Start>{}</Start><End>{}</End></Line>",
                ne(&s[0][..2]),
                ne(&s[1][..2])
            ));
        }
        heights.push((station, a[a.len() - 1].get(2).copied()));
        out.push_str("</CoordGeom>");
        let belongs = |item: &&Value| {
            item["properties"]["alignment"]
                .as_str()
                .map_or(axes.len() == 1, |v| v == name)
        };
        let mut profiles_found = false;
        for prof in profiles.iter().filter(belongs) {
            let pts = coords(prof, "LineString")?;
            let stations = numbers(prof, "stations")?;
            if stations.len() != pts.len() {
                return Err("Profile station count mismatch".into());
            }
            let values = stations
                .into_iter()
                .zip(pts.iter().map(|p| p.get(2).copied()))
                .collect::<Vec<_>>();
            profile(&mut out, &attr(prof, "name"), &values)?;
            used += 1;
            profiles_found = true;
        }
        if !profiles_found && heights.iter().all(|v| v.1.is_some()) {
            profile(&mut out, &escape(&name), &heights)?;
        }
        let secs = cross.iter().filter(belongs).collect::<Vec<_>>();
        if !secs.is_empty() {
            out.push_str("<CrossSects>");
        }
        for sec in &secs {
            let pts = coords(sec, "LineString")?;
            let offsets = numbers(sec, "offsets")?;
            let sta = sec["properties"]["station"]
                .as_f64()
                .ok_or("Missing cross-section station")?;
            if offsets.len() != pts.len() {
                return Err("Cross-section offset count mismatch".into());
            }
            out.push_str(&format!(
                "<CrossSect sta=\"{sta}\" name=\"{}\"><CrossSectSurf name=\"{}\">",
                attr(sec, "name"),
                attr(sec, "surface")
            ));
            for (p, d) in pts.iter().zip(offsets) {
                let z = p.get(2).ok_or("Missing section elevation")?;
                out.push_str(&format!("<CrossSectPnt>{d} {z}</CrossSectPnt>"));
            }
            out.push_str("</CrossSectSurf></CrossSect>");
            used += 1;
        }
        if !secs.is_empty() {
            out.push_str("</CrossSects>");
        }
        out.push_str("</Alignment>");
    }
    if used != profiles.len() + cross.len() {
        return Err("Unmatched or ambiguous alignment name".into());
    }
    if !axes.is_empty() {
        out.push_str("</Alignments>");
    }
    Ok(out)
}
fn numbers(f: &Value, key: &str) -> Result<Vec<f64>, String> {
    let v = &f["properties"][key];
    if let Some(s) = v.as_str() {
        serde_json::from_str(s)
    } else {
        serde_json::from_value(v.clone())
    }
    .map_err(|_| format!("Invalid {key}"))
}
fn profile(out: &mut String, name: &str, values: &[(f64, Option<f64>)]) -> Result<(), String> {
    out.push_str(&format!(
        "<Profile name=\"{name}\"><ProfAlign name=\"{name}\">"
    ));
    for (d, z) in values {
        let z = z.ok_or("Missing profile elevation")?;
        out.push_str(&format!("<PVI>{d} {z}</PVI>"));
    }
    out.push_str("</ProfAlign></Profile>");
    Ok(())
}
