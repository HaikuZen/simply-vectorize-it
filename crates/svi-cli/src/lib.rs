//! Decodifica delle immagini e motori di conversione, condivisi tra la riga di
//! comando e il benchmark.

use std::fmt;
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};

use image::{DynamicImage, ImageDecoder, ImageReader};
use svi_core::{Limits, Options, RgbaImage};

#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Decodifica PNG, JPEG, BMP o GIF (solo il primo fotogramma), applicando
/// l'orientamento EXIF. I limiti sono verificati prima di allocare i pixel.
pub fn decode(bytes: &[u8], limits: &Limits) -> Result<RgbaImage, Error> {
    let fail = |error: image::ImageError| Error(format!("immagine non leggibile: {error}"));
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| Error(format!("formato non riconosciuto: {error}")))?;
    let mut decoder_limits = image::Limits::default();
    decoder_limits.max_image_width = Some(limits.max_side);
    decoder_limits.max_image_height = Some(limits.max_side);
    // I decodificatori possono usare buffer intermedi a 16 bit per canale.
    decoder_limits.max_alloc = Some(limits.max_bytes().saturating_mul(3));
    reader.limits(decoder_limits);
    let mut decoder = reader.into_decoder().map_err(fail)?;
    let (width, height) = decoder.dimensions();
    limits
        .check(width, height)
        .map_err(|error| Error(error.to_string()))?;
    let orientation = decoder.orientation().map_err(fail)?;
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(fail)?;
    decoded.apply_orientation(orientation);
    let rgba = decoded.into_rgba8();
    let (width, height) = rgba.dimensions();
    RgbaImage::new(width, height, rgba.into_raw(), limits).map_err(|e| Error(e.to_string()))
}

/// Converte con il motore del progetto.
pub fn vectorize(image: &RgbaImage, options: &Options) -> Result<String, Error> {
    svi_core::vectorize(image, options).map_err(|error| Error(error.to_string()))
}

/// Motori disponibili: quello del progetto e VTracer, come linea di base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// Motore del progetto, in `svi-core`.
    Svi,
    /// VTracer con la configurazione predefinita (livelli sovrapposti).
    Vtracer,
    /// VTracer predefinito, ma con confini condivisi tra regioni adiacenti.
    VtracerCutout,
}

impl Engine {
    pub const ALL: [Self; 3] = [Self::Svi, Self::Vtracer, Self::VtracerCutout];

    pub fn name(self) -> &'static str {
        match self {
            Self::Svi => "svi",
            Self::Vtracer => "vtracer",
            Self::VtracerCutout => "vtracer-cutout",
        }
    }

    /// Converte con le impostazioni predefinite del motore.
    pub fn vectorize(self, image: &RgbaImage) -> Result<String, Error> {
        if self == Self::Svi {
            return vectorize(image, &Options::default());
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
    fn malformed_files_are_errors() {
        let limits = Limits::default();
        assert!(decode(b"", &limits).is_err());
        assert!(decode(b"non sono un'immagine", &limits).is_err());
        let valid = png(20, 20);
        for len in 0..valid.len() - 12 {
            assert!(decode(&valid[..len], &limits).is_err(), "troncato a {len}");
        }
    }

    #[test]
    fn limits_are_enforced() {
        let limits = Limits {
            max_side: 100,
            max_pixels: 300,
        };
        assert!(decode(&png(10, 10), &limits).is_ok());
        assert!(decode(&png(20, 20), &limits).is_err());
        assert!(decode(&png(101, 1), &limits).is_err());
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
