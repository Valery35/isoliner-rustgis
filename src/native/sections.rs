use super::*;
type Pt = [f64; 2];
pub(super) fn xy(v: &J) -> Res<Pt> {
    Ok([
        v[0].as_f64().ok_or("Missing X")?,
        v[1].as_f64().ok_or("Missing Y")?,
    ])
}
fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Pt, b: Pt) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn at(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<(f64, f64)> {
    let (r, s) = (sub(b, a), sub(d, c));
    let det = cross(r, s);
    if det == 0. {
        return None;
    }
    let t = cross(sub(c, a), s) / det;
    let u = cross(sub(c, a), r) / det;
    ((0. ..=1.).contains(&t) && (0. ..=1.).contains(&u)).then_some((t, u))
}
fn feature(kind: &str, v: J, props: J) -> J {
    json!({"type":"Feature","properties":props,"geometry":{"type":kind,"coordinates":v}})
}
pub(super) fn load(path: &Path) -> Res<(Vec<J>, Option<u16>)> {
    let mut fc: J = serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
    let epsg = fc["crs"]["properties"]["name"]
        .as_str()
        .and_then(|v| v.rsplit(':').next()?.parse().ok());
    if matches!(epsg, Some(4326 | 4258 | 4269 | 4284 | 4979)) {
        return Err("Use projected coordinates in metres".into());
    }
    Ok((
        fc["features"]
            .as_array_mut()
            .map(std::mem::take)
            .ok_or("Expected FeatureCollection")?,
        epsg,
    ))
}
pub(super) fn same(a: Option<u16>, b: Option<u16>) -> Res<()> {
    if a.is_some() && b.is_some() && a != b {
        Err("Source CRS mismatch".into())
    } else {
        Ok(())
    }
}
struct Axis {
    pts: Vec<Pt>,
    ds: Vec<f64>,
}
impl Axis {
    fn new(v: &J) -> Res<Self> {
        let mut pts = v
            .as_array()
            .ok_or("Expected a line")?
            .iter()
            .map(xy)
            .collect::<Res<Vec<_>>>()?;
        pts.dedup();
        if pts.len() < 2 {
            return Err("Zero length axis".into());
        }
        let mut ds = vec![0.];
        for (i, p) in pts.windows(2).enumerate() {
            let [x, y] = sub(p[1], p[0]);
            ds.push(ds[i] + x.hypot(y));
        }
        Ok(Self { pts, ds })
    }
    fn length(&self) -> f64 {
        self.ds[self.ds.len() - 1]
    }
    fn station(&self, i: usize, t: f64) -> f64 {
        self.ds[i] + t * (self.ds[i + 1] - self.ds[i])
    }
    fn locate(&self, d: f64) -> Res<Pt> {
        if !(0. ..=self.length()).contains(&d) {
            return Err("Station outside section".into());
        }
        let i = self.ds.partition_point(|&x| x < d).saturating_sub(1);
        Ok(lerp(
            self.pts[i],
            self.pts[i + 1],
            (d - self.ds[i]) / (self.ds[i + 1] - self.ds[i]),
        ))
    }
    fn project(&self, p: Pt) -> (f64, f64) {
        let mut best = (0., f64::INFINITY);
        for (i, pair) in self.pts.windows(2).enumerate() {
            let a = pair[0];
            let b = pair[1];
            let r = sub(b, a);
            let t = (dot(sub(p, a), r) / dot(r, r)).clamp(0., 1.);
            let [x, y] = sub(p, lerp(a, b, t));
            let gap = x.hypot(y);
            if gap < best.1 {
                best = (self.station(i, t), gap)
            }
        }
        best
    }
}
fn transform(c: &mut J, axis: &Axis, vex: f64, inverse: bool, z: Option<f64>) -> Res<()> {
    if c[0].is_number() {
        let [x, y] = xy(c)?;
        *c = if inverse {
            let [a, b] = axis.locate(x)?;
            json!([a, b, y / vex])
        } else {
            json!([
                axis.project([x, y]).0,
                z.or_else(|| c[2].as_f64()).ok_or("Missing elevation")? * vex
            ])
        };
    } else {
        for v in c.as_array_mut().ok_or("Invalid coordinates")? {
            transform(v, axis, vex, inverse, z)?
        }
    }
    Ok(())
}
fn grid_lines(axis: &Axis, p: &J, vex: f64, code: Option<u16>, shaft: bool) -> Res<Vec<J>> {
    let mut out = vec![];
    let files = p["layers"]
        .as_str()
        .unwrap_or("")
        .split([';', '\n'])
        .map(str::trim)
        .filter(|x| !x.is_empty());
    for file in files {
        let mut g = grid(Path::new(file))?;
        same(code, g.epsg())?;
        let (x, y) = g.origin();
        let gt = [x, g.cell.0, 0., y, 0., -g.cell.1];
        for (z, &m) in g.z.iter_mut().zip(&g.mask) {
            if m {
                *z = f64::NAN
            }
        }
        let mut stations = vec![];
        let mut points = vec![];
        if shaft {
            let r = number(p, "radius", 5., 0.001, 1e6)?;
            let count = (360. / number(p, "angle", 1., 0.01, 90.)?).ceil() as usize;
            for i in 0..=count {
                let a = std::f64::consts::TAU * i as f64 / count as f64;
                points.push([axis.pts[0][0] + r * a.sin(), axis.pts[0][1] + r * a.cos()]);
                stations.push(a * r);
            }
        } else {
            let step = number(p, "step", 1., 0.001, 1e6)?;
            for i in 0..axis.ds.len() - 1 {
                let n = ((axis.ds[i + 1] - axis.ds[i]) / step).ceil() as usize;
                if n > 1_000_000 - stations.len() {
                    return Err("Increase profile step".into());
                }
                for j in 0..n {
                    let d = axis.station(i, j as f64 / n as f64);
                    stations.push(d);
                    points.push(axis.locate(d)?);
                }
            }
            stations.push(axis.length());
            points.push(axis.locate(axis.length())?);
        }
        let (xs, ys): (Vec<_>, Vec<_>) = points.iter().map(|p| (p[0], p[1])).unzip();
        let heights =
            crate::section::sample_grid_points(&g.z, g.height, g.width, &gt, &xs, &ys, true);
        let mut line = vec![];
        for (d, h) in stations.into_iter().zip(heights).chain([(0., f64::NAN)]) {
            if h.is_finite() {
                line.push([d, h * vex]);
            } else {
                if line.len() >= 2 {
                    out.push(feature("LineString",json!(line),json!({"surface":Path::new(file).file_stem().and_then(|v|v.to_str()),"vex":vex})))
                }
                line.clear();
            }
        }
    }
    if out.is_empty() {
        return Err("No valid surface profile. Check DEM and coordinates".into());
    }
    Ok(out)
}
fn tin(axis: &Axis, ring: &J, vex: f64, out: &mut Vec<J>) -> Res<()> {
    let raw = ring.as_array().ok_or("PolygonZ triangle required")?;
    if raw.len() != 4 || raw[0] != raw[3] {
        return Err("Each TIN face must be one closed triangle".into());
    }
    for (i, seg) in axis.pts.windows(2).enumerate() {
        let r = sub(seg[1], seg[0]);
        let l = dot(r, r).sqrt();
        let mut cuts = vec![];
        for e in raw.windows(2) {
            let a = sub(xy(&e[0])?, seg[0]);
            let b = sub(xy(&e[1])?, seg[0]);
            let za = e[0][2].as_f64().ok_or("TIN requires Z")?;
            let zb = e[1][2].as_f64().ok_or("TIN requires Z")?;
            let (da, db) = (cross(r, a), cross(r, b));
            if da == 0. {
                cuts.push([dot(a, r) / l, za * vex])
            }
            if da * db < 0. {
                let t = da / (da - db);
                cuts.push([dot(lerp(a, b, t), r) / l, (za + (zb - za) * t) * vex]);
            }
        }
        if cuts.len() != 2 {
            continue;
        }
        cuts.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (a, b) = (cuts[0], cuts[1]);
        if a[0] > l || b[0] < 0. {
            continue;
        }
        let mut c = if a[0] < 0. {
            lerp(a, b, -a[0] / (b[0] - a[0]))
        } else {
            a
        };
        let mut d = if b[0] > l {
            lerp(a, b, (l - a[0]) / (b[0] - a[0]))
        } else {
            b
        };
        c[0] += axis.ds[i];
        d[0] += axis.ds[i];
        if c != d {
            out.push(feature(
                "LineString",
                json!([c, d]),
                json!({"face":out.len()}),
            ))
        }
    }
    Ok(())
}
fn intersects(axis: &Axis, f: &J, vex: f64, low: f64, high: f64, out: &mut Vec<J>) -> Res<()> {
    let g = &f["geometry"];
    let props = &f["properties"];
    let polygon = g["type"] == "Polygon";
    let rings = match g["type"].as_str() {
        Some("LineString") => vec![&g["coordinates"]],
        Some("Polygon" | "MultiLineString") => g["coordinates"]
            .as_array()
            .ok_or("Missing coordinates")?
            .iter()
            .collect(),
        _ => return Err("Expected LineString or Polygon".into()),
    };
    let mut events = vec![];
    for ring in &rings {
        for edge in ring.as_array().ok_or("Expected line")?.windows(2) {
            for (i, seg) in axis.pts.windows(2).enumerate() {
                if let Some((t, u)) = at(seg[0], seg[1], xy(&edge[0])?, xy(&edge[1])?) {
                    let z = edge[0][2]
                        .as_f64()
                        .zip(edge[1][2].as_f64())
                        .map(|(a, b)| (a + (b - a) * u) * vex);
                    events.push((axis.station(i, t), z));
                }
            }
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    events.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-8 && a.1 == b.1);
    if polygon {
        let mut cuts = vec![0.];
        cuts.extend(events.iter().map(|v| v.0));
        cuts.push(axis.length());
        for edge in cuts.windows(2) {
            let (a, b) = (edge[0], edge[1]);
            if b <= a {
                continue;
            }
            let [x, y] = axis.locate((a + b) / 2.)?;
            let mut inside = false;
            for ring in &rings {
                for edge in ring.as_array().ok_or("Ring")?.windows(2) {
                    let [u, v] = xy(&edge[0])?;
                    let [s, t] = xy(&edge[1])?;
                    if (v > y) != (t > y) && x < u + (y - v) * (s - u) / (t - v) {
                        inside = !inside;
                    }
                }
            }
            if inside {
                out.push(feature(
                    "Polygon",
                    json!([[[a, low], [b, low], [b, high], [a, high], [a, low]]]),
                    props.clone(),
                ));
            }
        }
    } else {
        for (x, z) in events {
            out.push(if let Some(h) = z {
                feature("Point", json!([x, h]), props.clone())
            } else {
                feature("LineString", json!([[x, low], [x, high]]), props.clone())
            })
        }
    }
    Ok(())
}
pub(super) fn height(f: &J, field: &str) -> Option<f64> {
    f["properties"][field]
        .as_f64()
        .or_else(|| f["properties"][field].as_str()?.parse().ok())
        .filter(|v| v.is_finite())
}
fn grade(axis: &Axis, marks: &[J], p: &J) -> Res<Vec<J>> {
    let tol = number(p, "tolerance", 1., 0., 1e6)?;
    let field = p["field"].as_str().unwrap_or("z");
    let mut ties = vec![];
    for f in marks {
        let v = &f["geometry"]["coordinates"];
        let prop = height(f, field);
        if f["geometry"]["type"] == "Point" {
            let (d, offset) = axis.project(xy(v)?);
            if offset <= tol {
                ties.push((
                    d,
                    prop.or_else(|| v[2].as_f64())
                        .ok_or("Missing point elevation")?,
                ));
            }
        } else if f["geometry"]["type"] == "LineString" {
            let pts = v.as_array().ok_or("Expected contour")?;
            if pts.len() < 2 {
                continue;
            }
            let z = prop
                .or_else(|| pts[0][2].as_f64())
                .ok_or("Missing contour elevation")?;
            for end in [&pts[0], &pts[pts.len() - 1]] {
                let (d, offset) = axis.project(xy(end)?);
                if offset <= tol {
                    ties.push((d, z));
                }
            }
            for e in pts.windows(2) {
                for (i, seg) in axis.pts.windows(2).enumerate() {
                    if let Some((t, _)) = at(seg[0], seg[1], xy(&e[0])?, xy(&e[1])?) {
                        ties.push((axis.station(i, t), z))
                    }
                }
            }
        } else {
            return Err("Use points and contours".into());
        }
    }
    if ties.is_empty() {
        return Err("No elevation ties in tolerance".into());
    }
    ties.sort_by(|a, b| a.0.total_cmp(&b.0));
    if ties
        .windows(2)
        .any(|p| (p[1].0 - p[0].0).abs() < 1e-8 && (p[1].1 - p[0].1).abs() > 1e-6)
    {
        return Err("Conflicting elevations at one station".into());
    }
    ties.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-8);
    let mut stations = axis.ds.clone();
    stations.extend(ties.iter().map(|t| t.0));
    stations.sort_by(f64::total_cmp);
    stations.dedup();
    stations
        .into_iter()
        .map(|d| {
            let [x, y] = axis.locate(d)?;
            Ok(json!([x, y, crate::section_inter::profile_y_at(&ties, d)]))
        })
        .collect()
}
fn wells(axis: &Axis, collars: &[J], p: &J, vex: f64) -> Res<Vec<J>> {
    let band = number(p, "distance", 50., 0., 1e8)?;
    let mut spans = std::collections::BTreeMap::<String, Vec<(f64, f64, String)>>::new();
    if let Some(file) = p["intervals"].as_str().filter(|s| !s.trim().is_empty()) {
        let mut r = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_path(file)
            .map_err(err)?;
        if !r
            .headers()
            .map_err(err)?
            .iter()
            .eq(["hole_id", "from", "to", "bed"])
        {
            return Err("CSV header: hole_id,from,to,bed".into());
        }
        for record in r.records() {
            let row = record.map_err(err)?;
            let a = row[1].parse::<f64>().map_err(err)?;
            let b = row[2].parse::<f64>().map_err(err)?;
            if !(a >= 0. && b > a && b.is_finite()) {
                return Err("Invalid interval".into());
            }
            spans
                .entry(row[0].into())
                .or_default()
                .push((a, b, row[3].into()));
        }
    }
    let mut out = vec![];
    for f in collars {
        let c = &f["geometry"]["coordinates"];
        let (d, gap) = axis.project(xy(c)?);
        if gap > band {
            continue;
        }
        let z = height(f, "z")
            .or_else(|| c[2].as_f64())
            .ok_or("Collar needs z")?;
        let key = &f["properties"]["hole_id"];
        let id = key
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| key.to_string());
        let mut props = f["properties"].clone();
        if !props.is_object() {
            props = json!({});
        }
        if !spans.is_empty() && key.is_null() {
            return Err("Intervals require hole_id on collars".into());
        }
        props["offset_m"] = json!(gap);
        if let Some(intervals) = spans.get(&id) {
            for (a, b, bed) in intervals {
                props["bed"] = json!(bed);
                props["from"] = json!(a);
                props["to"] = json!(b);
                out.push(feature(
                    "LineString",
                    json!([[d, (z - a) * vex], [d, (z - b) * vex]]),
                    props.clone(),
                ));
            }
        } else if let Some(depth) = height(f, "depth").filter(|h| *h > 0.) {
            out.push(feature(
                "LineString",
                json!([[d, z * vex], [d, (z - depth) * vex]]),
                props,
            ));
        } else {
            out.push(feature("Point", json!([d, z * vex]), props));
        }
    }
    Ok(out)
}
pub(super) fn run(id: &str, p: &J, dir: &Path) -> Res<Vec<PathBuf>> {
    let (routes, code) = load(path(p, "axis")?)?;
    let scale = number(p, "vex", 1., 0.001, 10000.)?;
    if id == "profile-grade" {
        let (marks, epsg) = load(path(p, "objects")?)?;
        same(code, epsg)?;
        let mut out = vec![];
        for mut line in routes {
            let axis = Axis::new(&line["geometry"]["coordinates"])?;
            line["geometry"]["coordinates"] = json!(grade(&axis, &marks, p)?);
            out.push(line);
        }
        return Ok(vec![geo(dir.join("graded.geojson"), out, code)?]);
    }
    let index = number(p, "index", 1., 1., 1e6)? as usize - 1;
    let v = &routes.get(index).ok_or("No such route")?["geometry"]["coordinates"];
    let shaft = id == "drawing-shaft";
    let axis = if shaft {
        let point = xy(v)?;
        Axis {
            pts: vec![point],
            ds: vec![0.],
        }
    } else {
        Axis::new(v)?
    };
    let inverse = id == "drawing-inverse";
    let mut out = vec![];
    if shaft || id == "drawing-grids" {
        out = grid_lines(&axis, p, scale, code, shaft)?;
    } else {
        let (features, epsg) = load(path(p, "objects")?)?;
        if !inverse {
            same(code, epsg)?
        }
        if id == "drawing-wells" {
            out = wells(&axis, &features, p, scale)?;
        } else {
            for mut f in features {
                let field = p["field"].as_str().unwrap_or("");
                let z = if field.is_empty() {
                    None
                } else {
                    Some(height(&f, field).ok_or("Missing elevation field")?)
                };
                match id {
                    "drawing-project" | "drawing-inverse" => {
                        transform(&mut f["geometry"]["coordinates"], &axis, scale, inverse, z)?;
                        out.push(f);
                    }
                    "drawing-tin" => tin(&axis, &f["geometry"]["coordinates"][0], scale, &mut out)?,
                    "drawing-cross" => {
                        let low = number(p, "lower", 0., -1e7, 1e7)?;
                        let high = number(p, "upper", 500., -1e7, 1e7)?;
                        if low >= high {
                            return Err("Upper elevation must exceed lower".into());
                        }
                        intersects(&axis, &f, scale, low * scale, high * scale, &mut out)?;
                    }
                    _ => return Err("Unknown section operation".into()),
                }
            }
        }
    }
    if out.is_empty() {
        return Err("No features on section".into());
    }
    let mut groups = std::collections::BTreeMap::<String, Vec<J>>::new();
    for f in out {
        let kind = f["geometry"]["type"].as_str().ok_or("Missing type")?;
        if !matches!(
            kind,
            "Point" | "LineString" | "Polygon" | "MultiPoint" | "MultiLineString" | "MultiPolygon"
        ) {
            return Err("Unsupported geometry".into());
        }
        groups.entry(kind.to_owned()).or_default().push(f);
    }
    groups
        .into_iter()
        .map(|(kind, features)| {
            geo(
                dir.join(format!("{kind}.geojson")),
                features,
                if inverse { code } else { None },
            )
        })
        .collect()
}
#[test]
fn bend_and_vex() {
    let axis = Axis::new(&json!([[0, 0], [5, 0], [5, 5]])).unwrap();
    let mut p = json!([5., 3., 4.]);
    transform(&mut p, &axis, 3., false, None).unwrap();
    assert_eq!(p, json!([8., 12.]));
    transform(&mut p, &axis, 3., true, None).unwrap();
    assert_eq!(p, json!([5., 3., 4.]));
    assert!(axis.locate(11.).is_err());
}
#[test]
fn vertical_face() {
    let axis = Axis::new(&json!([[0, 0], [10, 0]])).unwrap();
    let mut out = vec![];
    tin(
        &axis,
        &json!([[5, -1, 0], [5, 1, 0], [5, 0, 10], [5, -1, 0]]),
        1.,
        &mut out,
    )
    .unwrap();
    assert_eq!(out.len(), 1);
    let c = &out[0]["geometry"]["coordinates"];
    assert_eq!(c[0][0], c[1][0]);
    assert_ne!(c[0][1], c[1][1]);
}

#[test]
fn interpolation_at_bend_and_constant_ends() -> Res<()> {
    let axis = Axis::new(&json!([[0, 0], [5, 0], [5, 5]]))?;
    let marks = vec![
        feature("LineString", json!([[1, -1], [1, 1]]), json!({"z":20})),
        feature("Point", json!([5, 4, 36]), json!({})),
    ];
    let out = grade(&axis, &marks, &json!({"tolerance":0.1}))?;
    assert_eq!(out.len(), 5);
    assert_eq!(out[0][2], 20.);
    assert_eq!(out[2][2], 28.);
    assert_eq!(out[4][2], 36.);
    Ok(())
}
