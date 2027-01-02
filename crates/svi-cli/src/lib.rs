//! Motori di conversione, condivisi tra la riga di comando e il benchmark.

use std::panic::{AssertUnwindSafe, catch_unwind};

use svi_core::{Drawing, Edits, Hatch, Options, Plotter, RgbaImage, Segmentation};
pub use svi_decode::{Error, decode};

/// Converte con il motore del progetto.
pub fn vectorize(image: &RgbaImage, options: &Options) -> Result<Drawing, Error> {
    Segmentation::new(image, options)
        .and_then(|segmentation| segmentation.draw(&Edits::default(), options))
        .map_err(|error| Error(error.to_string()))
}

/// Motori disponibili: quello del progetto e VTracer, come linea di base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// Motore del progetto, in `svi-core`.
    Svi,
    /// Lo stesso, per le foto di disegni su carta.
    SviPaper,
    /// Sole linee per un plotter.
    SviPlotter,
    /// Sole linee, dalle foto di disegni su carta.
    SviPaperPlotter,
    /// VTracer con la configurazione predefinita (livelli sovrapposti).
    Vtracer,
    /// VTracer predefinito, ma con confini condivisi tra regioni adiacenti.
    VtracerCutout,
}

impl Engine {
    /// Motori per le immagini qualsiasi.
    pub const ALL: [Self; 3] = [Self::Svi, Self::Vtracer, Self::VtracerCutout];
    /// Motori per le foto di disegni su carta.
    pub const PHOTO: [Self; 3] = [Self::Svi, Self::SviPaper, Self::Vtracer];

    /// Motori che disegnano sole linee.
    pub const PLOTTERS: [Self; 2] = [Self::SviPlotter, Self::SviPaperPlotter];

    /// Dice se disegna sole linee, e con quali misure.
    pub fn plotter(self) -> Option<Plotter> {
        match self {
            // Con il retino, che si misura a parte e non cambia le altre linee.
            Self::SviPlotter => Some(Plotter {
                hatch: Hatch::Lines,
                ..Plotter::default()
            }),
            // Le linee più spesse di quei disegni arrivano a 1,8 mm.
            Self::SviPaperPlotter => Some(Plotter {
                max_line: 2.0,
                hatch: Hatch::Lines,
                ..Plotter::default()
            }),
            _ => None,
        }
    }

    /// Dice se un motore ha questo nome.
    pub fn named(name: &str) -> bool {
        let mut known = Self::ALL.iter().chain(&Self::PHOTO).chain(&Self::PLOTTERS);
        known.any(|engine| engine.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Svi => "svi",
            Self::SviPaper => "svi-carta",
            Self::SviPlotter => "svi-plotter",
            Self::SviPaperPlotter => "svi-carta-plotter",
            Self::Vtracer => "vtracer",
            Self::VtracerCutout => "vtracer-cutout",
        }
    }

    /// Converte con le impostazioni predefinite del motore.
    pub fn vectorize(self, image: &RgbaImage) -> Result<String, Error> {
        if !matches!(self, Self::Vtracer | Self::VtracerCutout) {
            let options = Options {
                paper: matches!(self, Self::SviPaper | Self::SviPaperPlotter),
                plotter: self.plotter(),
                ..Options::default()
            };
            return vectorize(image, &options).map(|drawing| drawing.svg);
        }
        let mut config = vtracer::Config::default();
        if self == Self::VtracerCutout {
            config.hierarchical = vtracer::Hierarchical::Cutout;
        }
        let input = vtracer::ColorImage {
            pixels: image.pixels().to_vec(),
            width: image.width() as usize,
            height: image.height() as usize,
        };
        // Un panic in una dipendenza deve diventare un errore, non un arresto.
        catch_unwind(AssertUnwindSafe(|| {
            config.build().and_then(|pipeline| pipeline.to_svg(&input))
        }))
        .map_err(|_| Error("errore interno di VTracer".to_owned()))?
        .map_err(|error| Error(format!("VTracer: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use svi_core::Limits;

    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, _| {
            if x < width / 2 {
                image::Rgba([200, 20, 30, 255])
            } else {
                image::Rgba([255; 4])
            }
        });
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn engines_are_deterministic_and_self_contained() {
        let image = decode(&png(64, 40), &Limits::default()).unwrap();
        for engine in Engine::ALL {
            let svg = engine.vectorize(&image).unwrap();
            assert_eq!(svg, engine.vectorize(&image).unwrap());
            assert!(svg.contains(" fill=\""));
            assert!(!svg.contains("<script") && !svg.contains("href"));
        }
    }

    #[test]
    fn tiny_images_do_not_panic() {
        for (w, h) in [(1, 1), (1, 7), (2, 2), (3, 1)] {
            let image = decode(&png(w, h), &Limits::default()).unwrap();
            for engine in Engine::ALL {
                let _ = engine.vectorize(&image);
            }
        }
    }
}
