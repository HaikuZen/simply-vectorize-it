//! Decodifica delle immagini, condivisa tra riga di comando, benchmark e browser:
//! lo stesso file dà ovunque gli stessi pixel.

use std::fmt;
use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageReader};
use svi_core::{Limits, RgbaImage};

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
}
