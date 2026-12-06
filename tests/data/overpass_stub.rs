// SPDX-License-Identifier: Apache-2.0
// A curl stand-in for the empty-map host regression. No network access.
fn main() {
    const PEAK: &str = r#"{"elements":[{"type":"node","id":17,"lat":45.98,"lon":7.66,"tags":{"natural":"peak","name":"Control peak","ele":"4478"}}]}"#;
    let args: Vec<_> = std::env::args().collect();
    assert!(args.iter().any(|a| a.contains(r#"node["natural"="peak"]"#)));
    assert!(args.iter().any(|a| a == "https://overpass.invalid/control"));
    println!("{PEAK}");
}
