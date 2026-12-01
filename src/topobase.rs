// SPDX-License-Identifier: Apache-2.0
use rustgis_kit::{Call, Lang};
use serde_json::{Value as J, json};
use std::process::Command;

pub(crate) const ENDPOINTS: [&str; 3] = [
    "https://overpass-api.de/api/interpreter",
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
    "https://overpass.private.coffee/api/interpreter",
];

const LAYERS: [(&str, &str, &str, &[&str]); 5] = [
    (
        "watercourses",
        "Watercourses",
        "Водотоки",
        &["way[\"waterway\"~\"^(river|stream|canal)$\"]"],
    ),
    (
        "waterbodies",
        "Water bodies",
        "Водоёмы",
        &[
            "way[\"natural\"=\"water\"]",
            "relation[\"natural\"=\"water\"]",
        ],
    ),
    ("peaks", "Peaks", "Вершины", &["node[\"natural\"=\"peak\"]"]),
    (
        "breaks",
        "Cliffs and embankments",
        "Обрывы и насыпи",
        &[
            "way[\"natural\"=\"cliff\"]",
            "way[\"man_made\"=\"embankment\"]",
        ],
    ),
    (
        "coastline",
        "Coastline",
        "Береговая линия",
        &["way[\"natural\"=\"coastline\"]"],
    ),
];

type Point = [f64; 2];

pub(crate) fn run(host: &mut dyn Call, params: &J, lang: Lang) -> Result<J, String> {
    let (layers, counts) = load(params, lang)?;
    for (name, features, _) in layers {
        host.call(
            "host.addLayer",
            json!({
                "name": name, "geojson": {"type":"FeatureCollection","features":features}
            }),
        )?;
    }
    Ok(json!({"counts":counts,"messages":[CREDIT]}))
}

const CREDIT: &str = "© OpenStreetMap contributors, ODbL.";
type Layer = (&'static str, Vec<J>, usize);

fn load(params: &J, lang: Lang) -> Result<(Vec<Layer>, serde_json::Map<String, J>), String> {
    let coordinate = |key: &str| {
        params[key]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("Missing or invalid coordinate: {key}"))
    };
    let bounds = [
        coordinate("west")?,
        coordinate("south")?,
        coordinate("east")?,
        coordinate("north")?,
    ];
    let [west, south, east, north] = bounds;
    if west < -180.0
        || east > 180.0
        || south < -90.0
        || north > 90.0
        || west >= east
        || south >= north
    {
        return Err("Invalid WGS 84 extent.".into());
    }
    let area = (east - west) * (north - south);
    let limit = params["max_area"].as_f64().unwrap_or(0.5);
    if !limit.is_finite() || limit <= 0.0 || area > limit {
        return Err(format!(
            "Extent area {area:.3} exceeds the limit of {limit:.3} square degrees."
        ));
    }
    let timeout = params["timeout"].as_f64().unwrap_or(90.0);
    if !(10.0..=300.0).contains(&timeout) || timeout.fract() != 0.0 {
        return Err("Overpass timeout must be a whole number between 10 and 300 seconds.".into());
    }
    let enabled = LAYERS.map(|(key, _, _, _)| params[key].as_bool().unwrap_or(key != "coastline"));
    if !enabled.iter().any(|&selected| selected) {
        return Err("Select at least one topographic layer.".into());
    }
    let mut query = format!("[out:json][timeout:{timeout}];(");
    for (i, (_, _, _, filters)) in LAYERS.iter().enumerate() {
        if enabled[i] {
            for filter in *filters {
                query.push_str(&format!(
                    "{filter}({south:.7},{west:.7},{north:.7},{east:.7});"
                ));
            }
        }
    }
    query.push_str(");out geom qt;");
    let answer = download(&query, timeout as u64)?;
    let features = parse(&answer, bounds)?;
    let mut counts = serde_json::Map::new();
    let mut layers = Vec::new();
    for (i, ((key, en, ru, _), features)) in LAYERS.iter().zip(features).enumerate() {
        if !enabled[i] {
            continue;
        }
        counts.insert((*key).to_owned(), json!(features.len()));
        if !features.is_empty() || crate::output::destination(params, &format!("out_{key}")).is_some() {
            let name = match lang {
                Lang::Ru => ru,
                Lang::En => en,
            };
            layers.push((*name, features, i));
        }
    }
    Ok((layers, counts))
}

pub(crate) fn tool(values: &crate::tools::Values<'_>) -> Result<(J, Vec<String>), String> {
    let params = J::Object(
        values
            .tool
            .params
            .iter()
            .map(|param| (param.key.to_ascii_lowercase(), values.get(&param.key)))
            .collect(),
    );
    let (layers, _) = load(&params, values.lang)?;
    let mut output = serde_json::Map::new();
    let mut messages = vec![CREDIT.to_owned()];
    for (name, features, category) in layers {
        messages.push(format!("{name}: {}", features.len()));
        let features = features
            .into_iter()
            .map(|feature| {
                let coordinates = &feature["geometry"]["coordinates"];
                let geometry = match category {
                    1 => json!({"rings": coordinates}),
                    2 => json!({"xyz": coordinates}),
                    _ => json!({"points": coordinates}),
                };
                json!({"geometry": geometry, "named": feature["properties"]})
            })
            .collect::<Vec<_>>();
        output.insert(
            format!("OUT_{}", LAYERS[category].0.to_ascii_uppercase()),
            json!({"name":name,"features":features}),
        );
    }
    if output.is_empty() {
        messages.push(
            match values.lang {
                Lang::Ru => "В рамках запроса объектов нет.",
                Lang::En => "No features found in the selected extent.",
            }
            .into(),
        );
    }
    Ok((J::Object(output), messages))
}

pub(crate) fn declaration(manifest: &J) -> Result<rustgis_kit::catalog::Tool, String> {
    let command = manifest["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|cmd| cmd["id"] == "topobase-osm")
        .ok_or("Missing OSM command form")?;
    let translated = |label: &str| {
        manifest["i18n"]["ru"][label]
            .as_str()
            .unwrap_or(label)
            .to_owned()
    };
    let fields = command["form"]
        .as_array()
        .ok_or("Missing OSM form fields")?;
    let mut params = fields.iter().filter_map(|field| {
        let label = field["label"].as_str()?;
        Some(json!({"key":field["name"],"kind":field["kind"],"optional":field["required"] != true,
            "label":{"en":label,"ru":translated(label)},"default":field["default"]}))
    }).collect::<Vec<_>>();
    for (key,en,ru,_) in LAYERS {
        params.push(json!({"key":format!("OUT_{}",key.to_ascii_uppercase()),"kind":"string","optional":true,"label":{"en":en,"ru":ru}}));
    }
    let help = command["help"].as_str().unwrap_or_default();
    serde_json::from_value(json!({
        "name":"topobase_osm_tool","code":"2.02",
        "title":{"en":"Download OSM topographic base","ru":"Загрузка топоосновы OSM"},
        "help":{"en":help,"ru":translated(help)},"params":params
    }))
    .map_err(|e| e.to_string())
}

fn download(query: &str, timeout: u64) -> Result<J, String> {
    let deadline = (timeout + 10).to_string();
    let mut errors = Vec::new();
    let custom = std::env::var("ISOLINER_OVERPASS_URL").ok();
    if custom
        .as_deref()
        .is_some_and(|url| !url.starts_with("https://"))
    {
        return Err("ISOLINER_OVERPASS_URL must use HTTPS.".into());
    }
    for url in custom.as_deref().into_iter().chain(ENDPOINTS) {
        let response = Command::new("curl")
            .args([
                "-fsS",
                "--connect-timeout",
                "10",
                "--max-time",
                &deadline,
                "--max-filesize",
                "33554432",
                "--user-agent",
                "Isoliner-RustGIS (https://www.informpp.ru/)",
                "--get",
                "--header",
                "Accept: application/json",
                "--data-urlencode",
                &format!("data={query}"),
                url,
            ])
            .output()
            .map_err(|e| e.to_string())?;
        if response.status.success() {
            match serde_json::from_slice::<J>(&response.stdout) {
                Ok(answer) if answer["remark"].is_null() && answer["elements"].is_array() => {
                    return Ok(answer);
                }
                Ok(answer) => errors.push(format!("{url}: {}", answer["remark"])),
                Err(e) => errors.push(format!("{url}: {e}")),
            }
        } else {
            errors.push(format!(
                "{url}: {}",
                String::from_utf8_lossy(&response.stderr).trim()
            ));
        }
    }
    Err(errors.join("\n"))
}

fn point(value: &J) -> Option<Point> {
    Some([value["lon"].as_f64()?, value["lat"].as_f64()?])
}

fn coordinates(value: &J) -> Vec<Point> {
    value["geometry"]
        .as_array()
        .and_then(|points| points.iter().map(point).collect())
        .unwrap_or_default()
}

fn rings(segments: impl Iterator<Item = Vec<Point>>) -> Vec<Vec<Point>> {
    let mut pending: Vec<_> = segments.filter(|line| line.len() >= 2).collect();
    let mut rings = Vec::new();
    while let Some(mut ring) = pending.pop() {
        while ring.first() != ring.last() {
            let end = ring.last();
            let Some(i) = pending
                .iter()
                .position(|line| line.first() == end || line.last() == end)
            else {
                break;
            };
            let mut line = pending.swap_remove(i);
            if line.last() == end {
                line.reverse();
            }
            ring.extend(line.into_iter().skip(1));
        }
        if ring.len() >= 4 && ring.first() == ring.last() {
            rings.push(ring);
        }
    }
    rings
}

fn parse(answer: &J, bounds: [f64; 4]) -> Result<[Vec<J>; 5], String> {
    let mut layers: [Vec<J>; 5] = Default::default();
    let [west, south, east, north] = bounds;
    let inside = |p: Point| west <= p[0] && p[0] <= east && south <= p[1] && p[1] <= north;
    for el in answer["elements"]
        .as_array()
        .ok_or("Overpass response has no elements array.")?
    {
        let tags = &el["tags"];
        let kind = el["type"].as_str().unwrap_or_default();
        let natural = tags["natural"].as_str().unwrap_or_default();
        let waterway = tags["waterway"].as_str().unwrap_or_default();
        let mut properties = json!({"name":tags["name"],"osm_id":el["id"]});
        let feature = |kind, coords, props: &J| {
            json!({"type":"Feature",
            "geometry":{"type":kind,"coordinates":coords},"properties":props})
        };
        match (kind, natural) {
            ("node", "peak") => {
                if let Some(p) = point(el) {
                    let elevation = tags["ele"].as_str().unwrap_or("").replace(',', ".");
                    properties["ele"] = json!(
                        elevation
                            .split_whitespace()
                            .next()
                            .and_then(|value| value.parse::<f64>().ok())
                            .filter(|v| v.is_finite())
                    );
                    layers[2].push(feature("Point", json!(p), &properties));
                }
            }
            ("relation", "water") => {
                properties["water"] = tags["water"].clone();
                let outer = el["members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|m| m["type"] == "way" && (m["role"] == "outer" || m["role"] == ""))
                    .map(coordinates);
                for ring in rings(outer) {
                    layers[1].push(feature("Polygon", json!([ring]), &properties));
                }
            }
            ("way", "water") => {
                properties["water"] = tags["water"].clone();
                let line = coordinates(el);
                if line.len() >= 4 && line.first() == line.last() {
                    layers[1].push(feature("Polygon", json!([line]), &properties));
                }
            }
            ("way", _) => {
                let i = if matches!(waterway, "river" | "stream" | "canal") {
                    properties["waterway"] = json!(waterway);
                    0
                } else if natural == "cliff" || tags["man_made"] == "embankment" {
                    properties["kind"] = json!(if natural == "cliff" {
                        "cliff"
                    } else {
                        "embankment"
                    });
                    3
                } else if natural == "coastline" {
                    4
                } else {
                    continue;
                };
                let line = coordinates(el);
                let mut piece = Vec::new();
                for (j, &p) in line.iter().enumerate() {
                    if inside(p)
                        || (j > 0 && inside(line[j - 1]))
                        || line.get(j + 1).is_some_and(|&p| inside(p))
                    {
                        piece.push(p);
                    } else if !piece.is_empty() {
                        if piece.len() >= 2 {
                            layers[i].push(feature("LineString", json!(piece), &properties));
                        }
                        piece.clear();
                    }
                }
                if piece.len() >= 2 {
                    layers[i].push(feature("LineString", json!(piece), &properties));
                }
            }
            _ => {}
        }
    }
    Ok(layers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_qgis_topographic_layers_and_stitches_water_relation() {
        let a = json!({"lon":1.0,"lat":1.0});
        let b = json!({"lon":2.0,"lat":1.0});
        let c = json!({"lon":2.0,"lat":2.0});
        let d = json!({"lon":1.0,"lat":2.0});
        let far = json!({"lon":10.0,"lat":10.0});
        let answer = json!({"elements":[
            {"type":"way","id":9,"tags":{"waterway":"stream"},"geometry":[a,b,far,far]},
            {"type":"relation","id":10,"tags":{"natural":"water","water":"lake"},"members":[
                {"type":"way","role":"outer","geometry":[a,b,c]},
                {"type":"way","role":"outer","geometry":[a,d,c]}
            ]},
            {"type":"node","id":11,"tags":{"natural":"peak","ele":"543,5 m"},"lon":1.5,"lat":1.5},
            {"type":"way","id":12,"tags":{"man_made":"embankment"},"geometry":[b,c]},
            {"type":"way","id":13,"tags":{"natural":"coastline"},"geometry":[c,d]}
        ]});
        let layers = parse(&answer, [0.0, 0.0, 3.0, 3.0]).unwrap();
        assert_eq!(layers.each_ref().map(Vec::len), [1; 5]);
        assert_eq!(
            layers[0][0]["geometry"]["coordinates"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            layers[1][0]["geometry"]["coordinates"][0]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        assert_eq!(layers[2][0]["properties"]["ele"], 543.5);
        assert_eq!(layers[3][0]["properties"]["kind"], "embankment");
    }
}
