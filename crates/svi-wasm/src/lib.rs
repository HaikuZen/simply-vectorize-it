//! Binding WebAssembly. In M0 espone solo versione e validazione dell'ingresso.

use svi_core::{Limits, validate_rgba};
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
