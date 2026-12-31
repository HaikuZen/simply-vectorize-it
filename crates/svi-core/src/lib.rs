//! Tipi di base di Simply Vectorize It.
//!
//! Il crate non fa I/O e non dipende dal browser. In M0 contiene solo
//! l'immagine di ingresso, i limiti e gli errori: gli algoritmi arrivano da M1.

use std::fmt;

/// Limiti applicati prima di allocare o elaborare un'immagine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Lato massimo, in pixel.
    pub max_side: u32,
    /// Numero massimo di pixel. L'immagine RGBA occupa quattro byte per pixel.
    pub max_pixels: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_side: 8192,
            max_pixels: 16 * 1024 * 1024,
        }
    }
}

impl Limits {
    /// Verifica le dimensioni senza allocare.
    pub fn check(&self, width: u32, height: u32) -> Result<(), Error> {
        if width == 0 || height == 0 {
            return Err(Error::EmptyImage);
        }
        let pixels = u64::from(width) * u64::from(height);
        if width > self.max_side || height > self.max_side || pixels > self.max_pixels {
            return Err(Error::TooLarge { width, height });
        }
        Ok(())
    }

    /// Byte massimi occupati da un'immagine RGBA entro i limiti.
    pub fn max_bytes(&self) -> u64 {
        self.max_pixels.saturating_mul(4)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    EmptyImage,
    TooLarge { width: u32, height: u32 },
    WrongBufferLength { expected: u64, actual: u64 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyImage => write!(f, "l'immagine è vuota"),
            Self::TooLarge { width, height } => {
                write!(f, "immagine {width}×{height} oltre i limiti consentiti")
            }
            Self::WrongBufferLength { expected, actual } => {
                write!(f, "attesi {expected} byte RGBA, ricevuti {actual}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// Immagine RGBA a 8 bit, sRGB, con alfa non premoltiplicato.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>, limits: &Limits) -> Result<Self, Error> {
        validate_rgba(width, height, pixels.len(), limits)?;
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

/// Controlla dimensioni e lunghezza di un buffer RGBA.
pub fn validate_rgba(width: u32, height: u32, len: usize, limits: &Limits) -> Result<(), Error> {
    limits.check(width, height)?;
    let expected = u64::from(width) * u64::from(height) * 4;
    let actual = len as u64;
    if expected != actual {
        return Err(Error::WrongBufferLength { expected, actual });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_matching_buffer() {
        let image = RgbaImage::new(2, 3, vec![0; 24], &Limits::default()).unwrap();
        assert_eq!((image.width(), image.height()), (2, 3));
        assert_eq!(image.pixels().len(), 24);
    }

    #[test]
    fn rejects_bad_input_without_panicking() {
        let limits = Limits::default();
        assert_eq!(limits.check(0, 5), Err(Error::EmptyImage));
        assert!(matches!(
            limits.check(u32::MAX, u32::MAX),
            Err(Error::TooLarge { .. })
        ));
        assert!(matches!(
            limits.check(8192, 8192),
            Err(Error::TooLarge { .. })
        ));
        assert_eq!(
            validate_rgba(2, 2, 15, &limits),
            Err(Error::WrongBufferLength {
                expected: 16,
                actual: 15
            })
        );
    }
}
