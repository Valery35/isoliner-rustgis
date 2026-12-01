use crate::{output, product::Isoliner};
use rustgis_kit::{
    Call, Lang, Product,
    host::{Host, hello, parse_request},
};
use serde_json::{Value as J, json};
use std::io::{BufRead, Write};

/// The SDK builds project layers first. File exports need its final CRS, geometries and attributes.
fn answer(product: &Isoliner, host: &mut dyn Call, request: &J, lang: Lang) -> J {
    let Some(tool) = request["id"]
        .as_str()
        .and_then(|id| product.catalog.by_rg_id(id))
    else {
        return rustgis_kit::runner::answer(product, host, request, lang);
    };
    let outputs = output::vector_keys(&tool.name);
    let params = &request["params"];
    if request["kind"] != "tool"
        || !outputs
            .iter()
            .any(|key| output::destination(params, &key.to_ascii_lowercase()).is_some())
    {
        return rustgis_kit::runner::answer(product, host, request, lang);
    }
    let store = product.store();
    let mut prepared = match rustgis_kit::tool::prepare(
        &product.catalog,
        product.options(),
        &store,
        request,
        lang,
    ) {
        Ok(p) => p,
        Err(reply) => return reply,
    };
    if let Some(frame) = product.native_frame(tool) {
        prepared.frame = rustgis_kit::geom::Frame::Native(frame);
    }
    let (results, messages) = match product.compute(tool, &prepared.values, lang) {
        Ok(value) => value,
        Err(rustgis_kit::Failure::Run(error) | rustgis_kit::Failure::Values(error)) => {
            return json!({"error":error});
        }
    };
    let mut finished = rustgis_kit::tool::finish(&prepared, &results, messages, &store, lang);
    match output::save_vectors(tool, params, &results, &finished, lang) {
        Ok(paths) => {
            if let Some(messages) = finished.reply["ok"]["messages"].as_array_mut() {
                messages.extend(paths.into_iter().map(|p| json!(p)));
            }
            finished.reply
        }
        Err(message) => json!({"error":message}),
    }
}

pub fn serve(
    product: &Isoliner,
    mut input: impl BufRead,
    output: impl Write,
) -> Result<(), String> {
    let mut line = String::new();
    if input.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
        return Err("Missing request".into());
    }
    let mut host = Host::new(input, output);
    if let Some(language) = hello(&line) {
        while let Some(message) = host.next_message() {
            if let Some(command) = message.get("command") {
                let mut request = command.clone();
                if request.get("lang").is_none() {
                    request["lang"] = json!(language);
                }
                let mut reply = answer(
                    product,
                    &mut host,
                    &request,
                    Lang::of(request["lang"].as_str()),
                );
                reply["id"] = message["id"].clone();
                host.send(&reply)?;
            } else if let Some(event) = message["event"].as_str() {
                product.event(&mut host, event);
            }
        }
        Ok(())
    } else {
        let reply = match parse_request(&line) {
            Ok(request) => answer(
                product,
                &mut host,
                &request,
                Lang::of(request["lang"].as_str()),
            ),
            Err(error) => json!({"error":error}),
        };
        host.send(&reply)
    }
}
