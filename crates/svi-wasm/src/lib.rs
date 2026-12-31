//! Binding WebAssembly di `svi-decode` e `svi-core`.

use svi_core::{Limits, Options, RgbaImage};
use wasm_bindgen::prelude::*;

fn fail(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

/// Parametri della conversione, con i valori predefiniti di `svi-core`.
#[wasm_bindgen]
pub struct Settings(Options);

#[wasm_bindgen]
impl Settings {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Options::default())
    }

    /// Numero massimo di colori; `undefined` lo stima dall'immagine.
    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Option<u16> {
        self.0.colors
    }

    #[wasm_bindgen(setter)]
    pub fn set_colors(&mut self, value: Option<u16>) {
        self.0.colors = value;
    }

    #[wasm_bindgen(getter, js_name = minArea)]
    pub fn min_area(&self) -> u32 {
        self.0.min_area
    }

    #[wasm_bindgen(setter, js_name = minArea)]
    pub fn set_min_area(&mut self, value: u32) {
        self.0.min_area = value;
    }

    #[wasm_bindgen(getter)]
    pub fn tolerance(&self) -> f64 {
        self.0.tolerance
    }

    #[wasm_bindgen(setter)]
    pub fn set_tolerance(&mut self, value: f64) {
        self.0.tolerance = value;
    }

    #[wasm_bindgen(getter)]
    pub fn precision(&self) -> u8 {
        self.0.precision
    }

    #[wasm_bindgen(setter)]
    pub fn set_precision(&mut self, value: u8) {
        self.0.precision = value;
    }

    #[wasm_bindgen(getter, js_name = groupByColor)]
    pub fn group_by_color(&self) -> bool {
        self.0.group_by_color
    }

    #[wasm_bindgen(setter, js_name = groupByColor)]
    pub fn set_group_by_color(&mut self, value: bool) {
        self.0.group_by_color = value;
    }

    #[wasm_bindgen(getter, js_name = sealSeams)]
    pub fn seal_seams(&self) -> bool {
        self.0.seal_seams
    }

    #[wasm_bindgen(setter, js_name = sealSeams)]
    pub fn set_seal_seams(&mut self, value: bool) {
        self.0.seal_seams = value;
    }
}

/// Immagine decodificata, pronta per una o più conversioni.
#[wasm_bindgen]
pub struct Picture(RgbaImage);

#[wasm_bindgen]
impl Picture {
    /// Decodifica un file PNG, JPEG, BMP o GIF con i limiti predefiniti.
    pub fn decode(file: &[u8]) -> Result<Self, JsError> {
        svi_decode::decode(file, &Limits::default())
            .map(Self)
            .map_err(fail)
    }

    #[wasm_bindgen(js_name = fromRgba)]
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, JsError> {
        RgbaImage::new(width, height, rgba, &Limits::default())
            .map(Self)
            .map_err(fail)
    }

    #[wasm_bindgen(getter)]
    pub fn width(&self) -> u32 {
        self.0.width()
    }

    #[wasm_bindgen(getter)]
    pub fn height(&self) -> u32 {
        self.0.height()
    }

    /// Copia dei pixel RGBA.
    pub fn rgba(&self) -> Vec<u8> {
        self.0.pixels().to_vec()
    }

    /// Converte in SVG.
    pub fn vectorize(&self, settings: &Settings) -> Result<String, JsError> {
        svi_core::vectorize(&self.0, &settings.0).map_err(fail)
    }
}
