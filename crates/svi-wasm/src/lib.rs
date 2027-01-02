//! Binding WebAssembly di `svi-decode` e `svi-core`.

use svi_core::{Crop, Drawing, Edits, Hatch, Limits, Options, Plotter, RgbaImage, Segmentation};
use wasm_bindgen::prelude::*;

fn fail(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

/// Parametri della conversione, con i valori predefiniti di `svi-core`.
#[wasm_bindgen]
pub struct Settings {
    options: Options,
    /// Conservato anche quando il disegno non è per un plotter.
    plotter: Plotter,
}

#[wasm_bindgen]
impl Settings {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self {
            options: Options::default(),
            plotter: Plotter::default(),
        }
    }

    /// Numero massimo di colori; `undefined` lo stima dall'immagine.
    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Option<u16> {
        self.options.colors
    }

    #[wasm_bindgen(setter)]
    pub fn set_colors(&mut self, value: Option<u16>) {
        self.options.colors = value;
    }

    #[wasm_bindgen(getter, js_name = minArea)]
    pub fn min_area(&self) -> u32 {
        self.options.min_area
    }

    #[wasm_bindgen(setter, js_name = minArea)]
    pub fn set_min_area(&mut self, value: u32) {
        self.options.min_area = value;
    }

    /// Da 0 a 100; `undefined` lo sceglie dall'immagine.
    #[wasm_bindgen(getter)]
    pub fn detail(&self) -> Option<u8> {
        self.options.detail
    }

    #[wasm_bindgen(setter)]
    pub fn set_detail(&mut self, value: Option<u8>) {
        self.options.detail = value;
    }

    #[wasm_bindgen(getter)]
    pub fn tolerance(&self) -> f64 {
        self.options.tolerance
    }

    #[wasm_bindgen(setter)]
    pub fn set_tolerance(&mut self, value: f64) {
        self.options.tolerance = value;
    }

    #[wasm_bindgen(getter)]
    pub fn precision(&self) -> u8 {
        self.options.precision
    }

    #[wasm_bindgen(setter)]
    pub fn set_precision(&mut self, value: u8) {
        self.options.precision = value;
    }

    #[wasm_bindgen(getter, js_name = groupByColor)]
    pub fn group_by_color(&self) -> bool {
        self.options.group_by_color
    }

    #[wasm_bindgen(setter, js_name = groupByColor)]
    pub fn set_group_by_color(&mut self, value: bool) {
        self.options.group_by_color = value;
    }

    #[wasm_bindgen(getter, js_name = sealSeams)]
    pub fn seal_seams(&self) -> bool {
        self.options.seal_seams
    }

    #[wasm_bindgen(setter, js_name = sealSeams)]
    pub fn set_seal_seams(&mut self, value: bool) {
        self.options.seal_seams = value;
    }

    #[wasm_bindgen(getter)]
    pub fn gradients(&self) -> bool {
        self.options.gradients
    }

    #[wasm_bindgen(setter)]
    pub fn set_gradients(&mut self, value: bool) {
        self.options.gradients = value;
    }

    /// Foto di un disegno su carta.
    #[wasm_bindgen(getter)]
    pub fn paper(&self) -> bool {
        self.options.paper
    }

    #[wasm_bindgen(setter)]
    pub fn set_paper(&mut self, value: bool) {
        self.options.paper = value;
    }

    /// Disegno a sole linee, per un plotter.
    #[wasm_bindgen(getter)]
    pub fn plotter(&self) -> bool {
        self.options.plotter.is_some()
    }

    #[wasm_bindgen(setter)]
    pub fn set_plotter(&mut self, value: bool) {
        self.options.plotter = value.then_some(self.plotter);
    }

    /// Larghezza del disegno, in millimetri.
    #[wasm_bindgen(getter, js_name = plotWidth)]
    pub fn plot_width(&self) -> f64 {
        self.plotter.width
    }

    #[wasm_bindgen(setter, js_name = plotWidth)]
    pub fn set_plot_width(&mut self, value: f64) {
        self.plotter.width = value;
    }

    /// Spessore della penna, in millimetri.
    #[wasm_bindgen(getter)]
    pub fn pen(&self) -> f64 {
        self.plotter.pen
    }

    #[wasm_bindgen(setter)]
    pub fn set_pen(&mut self, value: f64) {
        self.plotter.pen = value;
    }

    /// Oltre questa larghezza una linea diventa un contorno.
    #[wasm_bindgen(getter, js_name = maxLine)]
    pub fn max_line(&self) -> f64 {
        self.plotter.max_line
    }

    #[wasm_bindgen(setter, js_name = maxLine)]
    pub fn set_max_line(&mut self, value: f64) {
        self.plotter.max_line = value;
    }

    /// Retino: `none`, `lines` o `cross`.
    #[wasm_bindgen(getter)]
    pub fn hatch(&self) -> String {
        match self.plotter.hatch {
            Hatch::None => "none",
            Hatch::Lines => "lines",
            Hatch::Cross => "cross",
        }
        .into()
    }

    #[wasm_bindgen(setter)]
    pub fn set_hatch(&mut self, value: &str) -> Result<(), JsError> {
        self.plotter.hatch = match value {
            "none" => Hatch::None,
            "lines" => Hatch::Lines,
            "cross" => Hatch::Cross,
            _ => return Err(fail("retino sconosciuto")),
        };
        Ok(())
    }

    #[wasm_bindgen(getter, js_name = hatchStep)]
    pub fn hatch_step(&self) -> f64 {
        self.plotter.hatch_step
    }

    #[wasm_bindgen(setter, js_name = hatchStep)]
    pub fn set_hatch_step(&mut self, value: f64) {
        self.plotter.hatch_step = value;
    }

    #[wasm_bindgen(getter, js_name = hatchAngle)]
    pub fn hatch_angle(&self) -> f64 {
        self.plotter.hatch_angle
    }

    #[wasm_bindgen(setter, js_name = hatchAngle)]
    pub fn set_hatch_angle(&mut self, value: f64) {
        self.plotter.hatch_angle = value;
    }
}

impl Settings {
    /// I parametri per plotter valgono in qualunque ordine siano stati scritti.
    fn options(&self) -> Options {
        Options {
            plotter: self.options.plotter.map(|_| self.plotter),
            ..self.options.clone()
        }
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

    /// Angoli del foglio fotografato, `x` e `y` per ciascuno; `undefined` se non
    /// si riconosce.
    pub fn sheet(&self) -> Option<Vec<f64>> {
        self.0.sheet().map(|corners| corners.concat())
    }

    /// Un'area raddrizzata, poi girata in senso orario di `turns` quarti di giro.
    pub fn crop(&self, corners: &[f64], turns: u8) -> Result<Self, JsError> {
        let (points, []) = corners.as_chunks::<2>() else {
            return Err(fail("angoli incompleti"));
        };
        let corners = points
            .try_into()
            .map_err(|_| fail("servono quattro angoli"))?;
        self.0
            .crop(&Crop { corners, turns }, &Limits::default())
            .map(Self)
            .map_err(fail)
    }

    /// Divide in regioni; dei parametri usa colori, area minima, dettaglio e carta.
    pub fn segment(&self, settings: &Settings) -> Result<Parts, JsError> {
        Segmentation::new(&self.0, &settings.options())
            .map(Parts)
            .map_err(fail)
    }
}

/// Segmentazione, da disegnare con o senza modifiche.
#[wasm_bindgen]
pub struct Parts(Segmentation);

#[wasm_bindgen]
impl Parts {
    /// Lato di un pixel dell'immagine nelle etichette: 1 o 2.
    pub fn scale(&self) -> u32 {
        self.0.scale()
    }

    /// Regione di ogni pixel, a partire da 1.
    pub fn labels(&self) -> Vec<u32> {
        self.0.labels().to_vec()
    }

    /// Indice nella palette di ogni regione; la posizione 0 non è usata.
    pub fn colors(&self) -> Vec<u16> {
        self.0.colors().to_vec()
    }

    /// Colori RGBA, quattro byte ciascuno.
    pub fn palette(&self) -> Vec<u8> {
        self.0.palette().as_flattened().to_vec()
    }

    /// Dettaglio usato; `undefined` se per questa immagine non ha effetto.
    pub fn detail(&self) -> Option<u8> {
        self.0.detail()
    }

    /// Dice se è la foto di un foglio, e il foglio è stato trovato.
    #[wasm_bindgen(js_name = onPaper)]
    pub fn on_paper(&self) -> bool {
        self.0.on_paper()
    }

    /// Disegna l'SVG. `palette` è la palette modificata, `regions` e `colors`
    /// sono le regioni ricolorate con il loro nuovo indice.
    pub fn draw(
        &self,
        settings: &Settings,
        palette: &[u8],
        regions: &[u32],
        colors: &[u16],
    ) -> Result<Sketch, JsError> {
        let (entries, rest) = palette.as_chunks::<4>();
        if !rest.is_empty() || regions.len() != colors.len() {
            return Err(fail("modifiche incomplete"));
        }
        let edits = Edits {
            // La palette di partenza non è una modifica.
            palette: (entries != self.0.palette()).then(|| entries.to_vec()),
            regions: regions
                .iter()
                .copied()
                .zip(colors.iter().copied())
                .collect(),
        };
        self.0
            .draw(&edits, &settings.options())
            .map(Sketch)
            .map_err(fail)
    }
}

/// Un SVG con la corrispondenza tra regioni di partenza e disegnate.
#[wasm_bindgen]
pub struct Sketch(Drawing);

#[wasm_bindgen]
impl Sketch {
    pub fn svg(&self) -> String {
        self.0.svg.clone()
    }

    /// Per ogni regione di partenza, quella disegnata a cui appartiene.
    pub fn groups(&self) -> Vec<u32> {
        self.0.groups.clone()
    }

    /// Per un plotter: millimetri disegnati e a penna alzata, linee, segmenti e
    /// penne; altrimenti `undefined`.
    pub fn plot(&self) -> Option<Vec<f64>> {
        let plot = self.0.plot?;
        let counts = [plot.strokes, plot.segments, plot.pens].map(|n| n as f64);
        Some([&[plot.drawn as f64, plot.travel as f64], &counts[..]].concat())
    }
}
