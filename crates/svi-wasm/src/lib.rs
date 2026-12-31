//! Binding WebAssembly di `svi-core`.

use svi_core::{Limits, Options, RgbaImage, validate_rgba};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// Controlla un buffer RGBA con i limiti predefiniti.
#[wasm_bindgen(js_name = validateRgba)]
pub fn validate(width: u32, height: u32, rgba: &[u8]) -> Result<(), JsError> {
    validate_rgba(width, height, rgba.len(), &Limits::default())
        .map_err(|error| JsError::new(&error.to_string()))
}

/// Converte pixel RGBA in SVG. Senza `colors` la palette è stimata.
#[wasm_bindgen]
pub fn vectorize(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    colors: Option<u16>,
) -> Result<String, JsError> {
    let options = Options {
        colors,
        ..Options::default()
    };
    RgbaImage::new(width, height, rgba, &Limits::default())
        .and_then(|image| svi_core::vectorize(&image, &options))
        .map_err(|error| JsError::new(&error.to_string()))
}
