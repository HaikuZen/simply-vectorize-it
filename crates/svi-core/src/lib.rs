//! Motore di Simply Vectorize It: da pixel RGBA a SVG.
//!
//! Il crate non fa I/O e non dipende dal browser. I passaggi sono palette,
//! regioni connesse, mappa planare dei confini, adattamento delle curve e
//! scrittura dell'SVG. Le immagini attese sono piatte e senza anti-aliasing:
//! altre immagini danno un risultato valido, ma con regioni in eccesso.

mod color;
mod fit;
mod palette;
mod regions;
mod svg;
mod topology;

use std::fmt;

/// Regioni massime dopo la fusione di quelle piccole: oltre, l'SVG sarebbe
/// inutilizzabile e la memoria necessaria eccessiva.
const MAX_REGIONS: usize = 500_000;

/// Parametri della conversione.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Numero massimo di colori, da 1 a 256. `None` lo stima dall'immagine.
    pub colors: Option<u16>,
    /// Le regioni con meno pixel di così si fondono con una vicina.
    pub min_area: u32,
    /// Distanza massima tra curva e bordo dei pixel, da 0,1 a 10 pixel.
    pub tolerance: f64,
    /// Cifre decimali delle coordinate, da 0 a 6.
    pub precision: u8,
    /// Raccoglie in un gruppo i tracciati consecutivi dello stesso colore.
    pub group_by_color: bool,
    /// Aggiunge sotto le regioni affiancate un tratto lungo il confine comune,
    /// perché l'anti-aliasing del visualizzatore non mostri lo sfondo. Aumenta
    /// il numero di nodi ma non cambia la forma visibile.
    pub seal_seams: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            colors: None,
            min_area: 4,
            tolerance: 0.6,
            precision: 2,
            group_by_color: false,
            seal_seams: true,
        }
    }
}

impl Options {
    fn check(&self) -> Result<(), Error> {
        if self.colors.is_some_and(|c| !(1..=256).contains(&c)) {
            return Err(Error::InvalidOption("il numero di colori va da 1 a 256"));
        }
        if !(0.1..=10.0).contains(&self.tolerance) {
            return Err(Error::InvalidOption("la tolleranza va da 0,1 a 10"));
        }
        if self.precision > 6 {
            return Err(Error::InvalidOption("la precisione va da 0 a 6 cifre"));
        }
        Ok(())
    }
}

/// Converte un'immagine in SVG. A parità di ingresso il risultato è identico.
pub fn vectorize(image: &RgbaImage, options: &Options) -> Result<String, Error> {
    options.check()?;
    let (width, height) = (image.width as usize, image.height as usize);
    let mut indexed = palette::build(image, options.colors);
    let regions = regions::segment(&mut indexed, width, height, options.min_area);
    if regions.areas.len() - 1 > MAX_REGIONS {
        return Err(Error::TooComplex);
    }
    let topology = topology::build(&regions);
    let curves = fit::fit_all(&topology, image.width, image.height, options.tolerance);
    Ok(svg::write(
        &regions,
        &indexed.palette,
        &topology,
        &curves,
        options,
    ))
}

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
    TooLarge {
        width: u32,
        height: u32,
    },
    WrongBufferLength {
        expected: u64,
        actual: u64,
    },
    InvalidOption(&'static str),
    /// Troppe regioni distinte per un SVG utilizzabile.
    TooComplex,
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
            Self::InvalidOption(message) => write!(f, "parametro non valido: {message}"),
            Self::TooComplex => write!(
                f,
                "immagine troppo complessa: aumentare l'area minima o ridurre i colori"
            ),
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

    fn image(width: u32, height: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> RgbaImage {
        let data = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| f(x, y))
            .collect();
        RgbaImage::new(width, height, data, &Limits::default()).unwrap()
    }

    const WHITE: [u8; 4] = [255; 4];
    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn a_square_is_two_paths() {
        let square = image(40, 40, |x, y| {
            let inside = (10..30).contains(&x) && (10..30).contains(&y);
            if inside { RED } else { WHITE }
        });
        let svg = vectorize(&square, &Options::default()).unwrap();
        assert_eq!(svg.matches("<path").count(), 2);
        // Il quadrato è esatto e lo sfondo non ha il foro.
        assert_eq!(svg.matches('Z').count(), 2);
        assert!(svg.contains("fill=\"#ff0000\""));
        for corner in ["10 10", "30 10", "30 30", "10 30"] {
            assert!(svg.contains(corner), "{svg}");
        }
        assert_eq!(svg, vectorize(&square, &Options::default()).unwrap());
    }

    #[test]
    fn touching_regions_hide_their_seam() {
        // Due metà colorate dentro uno sfondo bianco.
        let halves = image(40, 40, |x, y| match (x, y) {
            (10..20, 10..30) => RED,
            (20..30, 10..30) => [0, 0, 255, 255],
            _ => WHITE,
        });
        let sealed = vectorize(&halves, &Options::default()).unwrap();
        assert_eq!(sealed.matches("stroke=").count(), 1);
        let stroke = sealed.find("stroke=").unwrap();
        assert!(sealed.find("#ffffff").unwrap() < stroke);
        assert!(stroke < sealed.rfind("fill=\"#ff0000\"").unwrap());
        let options = Options {
            seal_seams: false,
            ..Options::default()
        };
        assert!(!vectorize(&halves, &options).unwrap().contains("stroke="));
    }

    #[test]
    fn colors_can_be_grouped() {
        let dots = image(40, 40, |x, y| {
            if x % 10 > 4 && y % 10 > 4 && x < 39 && y < 39 {
                RED
            } else {
                WHITE
            }
        });
        let options = Options {
            group_by_color: true,
            ..Options::default()
        };
        let svg = vectorize(&dots, &options).unwrap();
        assert_eq!(svg.matches("#ff0000").count(), 1);
        assert_eq!(svg.matches("<path").count(), 17);
    }

    #[test]
    fn holes_are_kept_under_transparency() {
        let ring = image(40, 40, |x, y| {
            let inside = (10..30).contains(&x) && (10..30).contains(&y);
            if inside { [0; 4] } else { RED }
        });
        let svg = vectorize(&ring, &Options::default()).unwrap();
        assert_eq!(svg.matches("<path").count(), 1);
        assert_eq!(svg.matches('Z').count(), 2);
    }

    #[test]
    fn extreme_images_do_not_panic() {
        for (w, h) in [(1, 1), (1, 9), (2, 2), (3, 1), (7, 5), (33, 2)] {
            for step in 1..5 {
                let odd = image(
                    w,
                    h,
                    |x, y| {
                        if (x / step + y) % 2 == 0 { RED } else { WHITE }
                    },
                );
                for min_area in [0, 1, 4, 1000] {
                    let options = Options {
                        min_area,
                        ..Options::default()
                    };
                    vectorize(&odd, &options).unwrap();
                }
            }
        }
        let noise = image(90, 70, |x, y| {
            let v = (x * 7919 + y * 104_729).wrapping_mul(2_654_435_761);
            [v as u8, (v >> 8) as u8, (v >> 16) as u8, (v >> 24) as u8]
        });
        vectorize(&noise, &Options::default()).unwrap();
        let empty = vectorize(&image(5, 5, |_, _| [0; 4]), &Options::default()).unwrap();
        assert!(!empty.contains("<path"));
    }

    #[test]
    fn invalid_options_are_errors() {
        let dot = image(1, 1, |_, _| RED);
        for options in [
            Options {
                colors: Some(0),
                ..Options::default()
            },
            Options {
                tolerance: f64::NAN,
                ..Options::default()
            },
            Options {
                precision: 9,
                ..Options::default()
            },
        ] {
            assert!(matches!(
                vectorize(&dot, &options),
                Err(Error::InvalidOption(_))
            ));
        }
    }
}
