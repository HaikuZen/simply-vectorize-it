//! Motore di Simply Vectorize It: da pixel RGBA a SVG.
//!
//! Il crate non fa I/O e non dipende dal browser. I passaggi sono palette,
//! regioni connesse, mappa planare dei confini, adattamento delle curve e
//! scrittura dell'SVG. I pixel di anti-aliasing non generano colori: danno la
//! posizione dei confini con precisione inferiore al pixel. Se l'immagine ha
//! artefatti JPEG li si attenua e si fondono le regioni che ne derivano. Le
//! sfumature sono regioni riempite con una sfumatura lineare.

mod color;
mod crop;
mod denoise;
mod edge;
mod fit;
mod fusion;
mod gradient;
mod graphite;
mod halo;
mod hatch;
mod ink;
mod letters;
mod merge;
mod mixture;
mod palette;
mod paper;
mod path;
mod plotter;
mod primitive;
mod print;
mod radial;
mod refine;
mod regions;
mod segmentation;
mod sheet;
mod strand;
mod svg;
mod topology;

use std::fmt;

pub use crop::Crop;
pub use plotter::{Hatch, PlotStats, Plotter};
pub use segmentation::{Drawing, Edits, Segmentation};

/// Regioni massime dopo la fusione di quelle piccole: oltre, l'SVG sarebbe
/// inutilizzabile e la memoria necessaria eccessiva.
const MAX_REGIONS: usize = 500_000;

/// Con gli artefatti JPEG: distanza tra colori da considerare uguali e salto di
/// colore, per pixel di confine, sotto il quale due regioni si fondono. Sono
/// multipli del rumore stimato, con un minimo.
const NOISY_COLOR: f32 = 4.0;
const MIN_NOISY_COLOR: f32 = 0.035;
const NOISY_MERGE: f32 = 6.0;
const MIN_NOISY_MERGE: f32 = 0.03;
/// Parte di queste soglie che resta con il dettaglio massimo.
const DETAILED: f32 = 0.3;
/// Con un po' di dettaglio ogni regione ha il proprio colore: distanza minima
/// tra due colori della palette, che non scende sotto il rumore.
const MIN_DETAILED_COLOR: f32 = 0.02;
/// Se un pixel su cinque si scosta più di così dal colore piatto che lo
/// rappresenta, l'immagine è dipinta o fotografica e non grafica piatta.
const PAINTED: f32 = 0.019;
/// Con meno pixel di così quasi tutti sono vicini a un bordo, e lo scarto non
/// distingue un dipinto da scritte molto compresse.
const MIN_PAINTED: usize = 10_000;
/// Dettaglio scelto per le immagini dipinte.
const PAINTED_DETAIL: u8 = 70;

/// Quanto semplificare forme e contorni, da 0 a 1, con il dettaglio usato: per
/// intero fino a quello scelto per i dipinti, per nulla con quello massimo. Le
/// immagini pulite e le zone piatte non si semplificano.
fn simplicity(detail: Option<u8>) -> f64 {
    match detail {
        None | Some(0) => 0.0,
        Some(d) => (f64::from(100 - d.min(100)) / f64::from(100 - PAINTED_DETAIL)).min(1.0),
    }
}

/// Parametri della conversione.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Numero massimo di colori, da 1 a 256. `None` lo stima dall'immagine.
    pub colors: Option<u16>,
    /// Le regioni con meno pixel di così si fondono con una vicina.
    pub min_area: u32,
    /// Con artefatti JPEG o trame: quanti passaggi di tono conservare, da 0 a
    /// 100. Zero dà zone di colore piatte e lettere pulite, valori alti volti e
    /// colori fedeli, con più nodi; oltre 70 i contorni si semplificano sempre
    /// meno. `None` lo sceglie dall'immagine.
    pub detail: Option<u8>,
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
    /// Riempie con una sfumatura lineare le regioni in cui il colore cambia
    /// gradualmente, e fonde quelle che ne sono fasce. Senza, ogni regione ha un
    /// colore solo.
    pub gradients: bool,
    /// Foto di un disegno su carta: toglie luce, ombre e ciò che sta attorno al
    /// foglio, e lascia pochi inchiostri sul bianco, senza
    /// sfumature. Ignora `detail`. Se la carta non si trova non ha effetto.
    pub paper: bool,
    /// Sole linee in millimetri, un livello per penna, al posto delle forme piene.
    /// Ignora `group_by_color` e `seal_seams`; con `gradients` le fasce di una
    /// sfumatura restano una zona sola.
    pub plotter: Option<Plotter>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            colors: None,
            min_area: 4,
            detail: None,
            tolerance: 0.6,
            precision: 2,
            group_by_color: false,
            seal_seams: true,
            gradients: true,
            paper: false,
            plotter: None,
        }
    }
}

impl Options {
    fn check(&self) -> Result<(), Error> {
        if self.colors.is_some_and(|c| !(1..=256).contains(&c)) {
            return Err(Error::InvalidOption("il numero di colori va da 1 a 256"));
        }
        if self.detail.is_some_and(|d| d > 100) {
            return Err(Error::InvalidOption("il dettaglio va da 0 a 100"));
        }
        if !(0.1..=10.0).contains(&self.tolerance) {
            return Err(Error::InvalidOption("la tolleranza va da 0,1 a 10"));
        }
        if self.precision > 6 {
            return Err(Error::InvalidOption("la precisione va da 0 a 6 cifre"));
        }
        self.plotter.as_ref().map_or(Ok(()), Plotter::check)
    }
}

/// Converte un'immagine in SVG. A parità di ingresso il risultato è identico.
pub fn vectorize(image: &RgbaImage, options: &Options) -> Result<String, Error> {
    let drawing = Segmentation::new(image, options)?.draw(&Edits::default(), options)?;
    Ok(drawing.svg)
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
    /// L'area da ritagliare non è valida.
    InvalidCrop(&'static str),
    /// La modifica non corrisponde alla segmentazione.
    InvalidEdit(&'static str),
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
            Self::InvalidCrop(message) => write!(f, "ritaglio non valido: {message}"),
            Self::InvalidEdit(message) => write!(f, "modifica non valida: {message}"),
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

    fn shapes(svg: &str) -> usize {
        ["<path", "<rect", "<circle", "<ellipse"]
            .into_iter()
            .map(|name| svg.matches(name).count())
            .sum()
    }

    const WHITE: [u8; 4] = [255; 4];
    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn a_square_is_two_rectangles() {
        let square = image(40, 40, |x, y| {
            let inside = (10..30).contains(&x) && (10..30).contains(&y);
            if inside { RED } else { WHITE }
        });
        let svg = vectorize(&square, &Options::default()).unwrap();
        assert_eq!(shapes(&svg), 2);
        // Il quadrato è esatto e lo sfondo non ha il foro.
        assert!(
            svg.contains(r##"<rect fill="#ff0000" x="10" y="10" width="20" height="20"/>"##),
            "{svg}"
        );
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
    fn small_touching_rectangles_keep_their_corners() {
        for (w, h) in (4..=24).flat_map(|w| [(w, 6), (w, 13), (w, 20), (w, 31)]) {
            let picture = image(2 * w + 12, h + 12, |x, y| {
                match (x.wrapping_sub(6) / w, (6..6 + h).contains(&y)) {
                    (0, true) => RED,
                    (1, true) => [0, 0, 255, 255],
                    _ => WHITE,
                }
            });
            let svg = path::absolute(&vectorize(&picture, &Options::default()).unwrap());
            assert!(!svg.contains('C'), "{w}×{h}: {svg}");
            let (x, bottom) = (6 + w, 6 + h);
            let left =
                format!("fill=\"#ff0000\" d=\"M{x} {bottom}L{x} 6L6 6L6 {bottom}L{x} {bottom}Z");
            assert!(svg.contains(&left), "{w}×{h}: {svg}");
        }
    }

    #[test]
    fn seams_follow_the_shared_border() {
        let halves = |around: [u8; 4]| {
            let picture = image(120, 120, |x, y| match (x, y) {
                (30..60, 30..90) => RED,
                (60..90, 30..90) => [0, 0, 255, 255],
                _ => around,
            });
            path::absolute(&vectorize(&picture, &Options::default()).unwrap())
        };
        // Su sfondo opaco il tratto è più largo.
        let (solid, clear) = (halves(WHITE), halves([0; 4]));
        assert!(solid.contains("stroke-width=\"1.75\""), "{solid}");
        assert!(!clear.contains("stroke-width"), "{clear}");
        for svg in [solid, clear] {
            let exact = ["d=\"M60 30L60 90\"", "d=\"M60 90L60 30\""];
            assert!(exact.iter().any(|d| svg.contains(d)), "{svg}");
        }
    }

    /// Due rettangoli affiancati, rosso e blu, su fondo bianco, a frazioni di
    /// pixel: le tre ascisse e le due ordinate dei lati.
    fn soft_pair([x0, x1, x2]: [f64; 3], [y0, y1]: [f64; 2]) -> RgbaImage {
        let cover = |p: u32, a: f64, b: f64| {
            (b.min(f64::from(p) + 1.0) - a.max(f64::from(p))).clamp(0.0, 1.0)
        };
        image(80, 60, |x, y| {
            let row = cover(y, y0, y1);
            let (red, blue) = (cover(x, x0, x1) * row, cover(x, x1, x2) * row);
            let white = 1.0 - red - blue;
            let level = |v: f64| (255.0 * v).round() as u8;
            [level(red + white), level(white), level(blue + white), 255]
        })
    }

    #[test]
    fn soft_touching_rectangles_are_accurate() {
        let mut next = 7u32;
        let mut random = |from: f64, size: f64| {
            next = next.wrapping_mul(1_103_515_245).wrapping_add(12345);
            from + size * f64::from(next >> 16) / 65536.0
        };
        let (mut wrong, mut total) = (0, 0);
        for _ in 0..200 {
            let x0 = random(5.0, 3.0);
            let x1 = x0 + random(6.0, 30.0);
            let x2 = x1 + random(6.0, 28.0);
            let (y0, y1) = (random(5.0, 3.0), random(20.0, 30.0));
            let picture = soft_pair([x0, x1, x2], [y0, y1]);
            let svg = path::absolute(&vectorize(&picture, &Options::default()).unwrap());
            for (color, left, right) in [("#ff0000", x0, x1), ("#0000ff", x1, x2)] {
                let start = format!("<path fill=\"{color}\" d=\"");
                let line = svg.lines().find_map(|l| l.strip_prefix(&start));
                let path = line.expect(&svg).trim_end_matches("Z\"/>");
                let near = |v: f64, a: f64, b: f64| (v - a).abs().min((v - b).abs()) < 0.15;
                let good = path[1..].split('L').all(|p| {
                    let p: Vec<f64> = p.split(' ').filter_map(|v| v.parse().ok()).collect();
                    p.len() == 2 && near(p[0], left, right) && near(p[1], y0, y1)
                });
                total += 1;
                wrong += usize::from(!good);
            }
        }
        // Ne sfugge qualcuno con un lato quasi allineato ai pixel.
        assert!(wrong * 40 <= total, "{wrong} sbagliati su {total}");
    }

    fn soft_halves() -> RgbaImage {
        soft_pair([10.3, 40.6, 71.8], [8.6, 45.4])
    }

    /// Regione di `soft_halves` che contiene un pixel, con il suo colore.
    fn at(parts: &Segmentation, x: usize, y: usize) -> (u32, u16) {
        let region = parts.labels()[y * 80 + x];
        (region, parts.colors()[region as usize])
    }

    #[test]
    fn merging_regions_keeps_the_outline() {
        let options = Options::default();
        let parts = Segmentation::new(&soft_halves(), &options).unwrap();
        let plain = parts.draw(&Edits::default(), &options).unwrap();
        assert_eq!(shapes(&plain.svg) - plain.svg.matches("stroke=").count(), 3);
        assert_eq!(plain.groups, [0, 1, 2, 3]);

        let ((red, _), (blue, color)) = (at(&parts, 20, 30), at(&parts, 60, 30));
        let edits = Edits {
            regions: vec![(red, color)],
            ..Edits::default()
        };
        let merged = parts.draw(&edits, &options).unwrap();
        assert_eq!(shapes(&merged.svg), 2, "{}", merged.svg);
        assert_eq!(merged.groups[red as usize], merged.groups[blue as usize]);
        // Il lato rosso resta nella posizione che dicevano i pixel rossi.
        let found = attributes(
            &merged.svg,
            "rect",
            "#0000ff",
            ["x", "y", "width", "height"],
        );
        for (a, b) in found.into_iter().zip([10.3, 8.6, 61.5, 36.8]) {
            assert!((a - b).abs() < 0.05, "{}", merged.svg);
        }
        assert_eq!(merged, parts.draw(&edits, &options).unwrap());
    }

    #[test]
    fn palette_edits_change_only_colors() {
        let options = Options::default();
        let parts = Segmentation::new(&soft_halves(), &options).unwrap();
        let plain = parts.draw(&Edits::default(), &options).unwrap().svg;
        let (_, red) = at(&parts, 20, 30);
        let (_, white) = at(&parts, 1, 1);
        let draw = |index: u16, color: [u8; 4]| {
            let mut palette = parts.palette().to_vec();
            palette[usize::from(index)] = color;
            let edits = Edits {
                palette: Some(palette),
                ..Edits::default()
            };
            parts.draw(&edits, &options).unwrap().svg
        };
        let same = |svg: &str| {
            let mut lines: Vec<String> = svg.lines().map(str::to_owned).collect();
            lines.sort();
            lines
        };
        assert_eq!(
            same(&draw(red, [0, 128, 0, 255])),
            same(&plain.replace("#ff0000", "#008000"))
        );
        // Rendere uguali due colori unisce le regioni vicine.
        assert_eq!(shapes(&draw(red, [0, 0, 255, 255])), 2);
        // Uno sfondo trasparente non si disegna.
        let clear = draw(white, [1, 2, 3, 0]);
        assert!(
            !clear.contains("#ffffff") && !clear.contains("#010203"),
            "{clear}"
        );
    }

    #[test]
    fn round_gradients_are_one_shape() {
        // Una sfera e una pillola con la luce fuori centro.
        for (flat, center) in [(1.0, [45.0, 40.0]), (2.0, [60.0, 85.0])] {
            let ball = image(120, 120, |x, y| {
                let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                if (x - 60.0).hypot((y - 60.0) * flat) > 50.0 {
                    return WHITE;
                }
                let far = (x - center[0]).hypot((y - center[1]) * flat);
                let level = |from: f64, rate: f64| (from - rate * far).round() as u8;
                [level(250.0, 1.6), level(200.0, 1.5), level(90.0, 0.5), 255]
            });
            let svg = vectorize(&ball, &Options::default()).unwrap();
            assert_eq!(svg.matches("<radialGradient").count(), 1, "{svg}");
            assert_eq!(shapes(&svg), 2, "{svg}");
            assert_eq!(svg.contains("gradientTransform"), flat > 1.0, "{svg}");
        }
    }

    /// Cielo sfumato sopra un prato di un colore solo.
    fn sky() -> RgbaImage {
        image(90, 120, |_, y| match y {
            0..90 => [120 + y as u8, 150, 220, 255],
            _ => [30, 120, 50, 255],
        })
    }

    #[test]
    fn a_ramp_is_one_shape() {
        let options = Options::default();
        let plain = Options {
            gradients: false,
            ..Options::default()
        };
        let (soft, flat) = (
            vectorize(&sky(), &options).unwrap(),
            vectorize(&sky(), &plain).unwrap(),
        );
        assert!(!flat.contains("url(") && shapes(&flat) > 5, "{flat}");
        // Il cielo, il prato di un colore solo e il tratto sotto la giuntura.
        assert_eq!(soft.matches("<linearGradient").count(), 1, "{soft}");
        assert_eq!(shapes(&soft) - soft.matches("stroke=").count(), 2);
        assert!(soft.contains("fill=\"#1e7832\""), "{soft}");
        // Ogni riferimento ha la sua definizione, prima dell'uso.
        let defs = soft.find("</defs>").unwrap();
        for (at, _) in soft.match_indices("url(#") {
            let id = soft[at + 5..].split(')').next().unwrap();
            assert!(at > defs && soft[..defs].contains(&format!("id=\"{id}\"")));
        }
        // Un disegno senza sfumature non cambia.
        let square = soft_halves();
        assert_eq!(
            vectorize(&square, &options).unwrap(),
            vectorize(&square, &plain).unwrap()
        );
    }

    #[test]
    fn edits_dissolve_a_fused_shape() {
        let options = Options::default();
        let parts = Segmentation::new(&sky(), &options).unwrap();
        let draw = |regions: Vec<(u32, u16)>, palette| {
            let edits = Edits { palette, regions };
            parts.draw(&edits, &options).unwrap()
        };
        let count = |d: &Drawing| d.svg.matches("<linearGradient").count();
        let at = |y: usize| parts.labels()[y * 90 + 45];
        let color = |r: u32| parts.colors()[r as usize];
        let (top, middle, meadow) = (at(0), at(45), at(110));
        let plain = draw(vec![], None);
        let group = |d: &Drawing, r: u32| d.groups[r as usize];
        assert_eq!(group(&plain, top), group(&plain, middle));
        assert_ne!(group(&plain, top), group(&plain, meadow));

        // Ricolorare una fascia scioglie il gruppo: le altre restano sfumate.
        let one = draw(vec![(middle, color(meadow))], None);
        assert_ne!(group(&one, top), group(&one, middle));
        assert!(count(&one) > 2, "{}", one.svg);
        let mut palette = parts.palette().to_vec();
        palette[usize::from(color(middle))] = RED;
        assert_eq!(count(&draw(vec![], Some(palette))), count(&one));
        // Ricolorarle tutte dà una forma sola.
        let sky: Vec<_> = (1..plain.groups.len() as u32)
            .filter(|&r| group(&plain, r) == group(&plain, top))
            .map(|r| (r, color(meadow)))
            .collect();
        let all = draw(sky, None);
        assert_eq!((count(&all), shapes(&all.svg)), (0, 1), "{}", all.svg);
        // Una modifica altrove non tocca il cielo.
        let mut palette = parts.palette().to_vec();
        palette[usize::from(color(meadow))] = RED;
        assert_eq!(count(&draw(vec![], Some(palette))), 1);
    }

    #[test]
    fn invalid_edits_are_errors() {
        let options = Options::default();
        let parts = Segmentation::new(&soft_halves(), &options).unwrap();
        let colors = parts.palette().len();
        for (palette, regions) in [
            (Some(vec![RED; colors + 1]), vec![]),
            (Some(vec![]), vec![]),
            (None, vec![(0, 0)]),
            (None, vec![(99, 0)]),
            (None, vec![(1, colors as u16)]),
        ] {
            let edits = Edits { palette, regions };
            assert!(matches!(
                parts.draw(&edits, &options),
                Err(Error::InvalidEdit(_))
            ));
        }
    }

    #[test]
    fn any_edit_of_a_messy_image_is_drawn() {
        let options = Options {
            min_area: 0,
            ..Options::default()
        };
        let mut next = 1u32;
        let mut random = |n: u32| {
            next = next.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (next >> 16) % n
        };
        for side in [2, 5, 24] {
            let cells: Vec<u32> = (0..side * side).map(|_| random(4)).collect();
            let messy = image(side, side, |x, y| {
                [WHITE, RED, [0, 0, 255, 255], [0; 4]][cells[(y * side + x) as usize] as usize]
            });
            let parts = Segmentation::new(&messy, &options).unwrap();
            let (regions, colors) = (parts.colors().len() as u32, parts.palette().len() as u32);
            for _ in 0..60 {
                let count = random(regions);
                let edits = Edits {
                    regions: (0..count)
                        .map(|_| (1 + random(regions - 1), random(colors) as u16))
                        .collect(),
                    ..Edits::default()
                };
                let drawing = parts.draw(&edits, &options).unwrap();
                assert_eq!(drawing.groups.len(), parts.colors().len());
            }
            // Un colore solo per tutto: resta l'immagine intera.
            let edits = Edits {
                regions: (1..regions).map(|r| (r, 0)).collect(),
                ..Edits::default()
            };
            let one = parts.draw(&edits, &options).unwrap();
            assert!(one.groups[1..].iter().all(|&g| g == 1));
        }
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
        assert_eq!(shapes(&svg), 17);
    }

    #[test]
    fn holes_are_kept_under_transparency() {
        let ring = image(40, 40, |x, y| {
            let inside = (10..30).contains(&x) && (10..30).contains(&y);
            if inside { [0; 4] } else { RED }
        });
        let svg = vectorize(&ring, &Options::default()).unwrap();
        assert_eq!(shapes(&svg), 1);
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
        assert_eq!(shapes(&empty), 0);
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
                detail: Some(101),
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

    #[test]
    fn antialiasing_gives_subpixel_positions() {
        // Un rettangolo con i lati a frazioni di pixel, su due colori.
        let (x0, x1, y0, y1) = (10.3f64, 31.8, 8.6, 25.4);
        let cover = |p: u32, a: f64, b: f64| {
            (b.min(f64::from(p) + 1.0) - a.max(f64::from(p))).clamp(0.0, 1.0)
        };
        let smooth = image(40, 36, |x, y| {
            let t = cover(x, x0, x1) * cover(y, y0, y1);
            let v = (255.0 * (1.0 - t)).round() as u8;
            [255, v, v, 255]
        });
        let svg = vectorize(&smooth, &Options::default()).unwrap();
        assert_eq!(shapes(&svg), 2, "{svg}");
        let expected = [x0, y0, x1 - x0, y1 - y0];
        let found = attributes(&svg, "rect", "#ff0000", ["x", "y", "width", "height"]);
        for (a, b) in found.into_iter().zip(expected) {
            assert!((a - b).abs() < 0.05, "{svg}");
        }
    }

    /// Attributi numerici dell'elemento con un certo nome e colore.
    fn attributes<const N: usize>(
        svg: &str,
        name: &str,
        color: &str,
        wanted: [&str; N],
    ) -> [f64; N] {
        let start = format!("<{name} fill=\"{color}\"");
        let line = svg.lines().find(|l| l.starts_with(&start)).expect(svg);
        wanted.map(|key| {
            let (_, rest) = line.split_once(&format!(" {key}=\"")).expect(line);
            rest.split('"').next().unwrap().parse().unwrap()
        })
    }

    /// Forma rossa su bianco, con la copertura calcolata su 16×16 campioni.
    fn smooth(side: u32, under: [u8; 4], inside: impl Fn(f64, f64) -> bool) -> RgbaImage {
        image(side, side, |x, y| {
            let hits = (0..256)
                .filter(|i| {
                    let (u, v) = (f64::from(i % 16) + 0.5, f64::from(i / 16) + 0.5);
                    inside(f64::from(x) + u / 16.0, f64::from(y) + v / 16.0)
                })
                .count() as u32;
            if under[3] == 0 {
                return [255, 0, 0, (hits * 255 / 256) as u8];
            }
            let v = (255 * (256 - hits) / 256) as u8;
            [255, v, v, 255]
        })
    }

    #[test]
    fn primitives_become_native_elements() {
        let options = Options::default();
        let disk = smooth(60, WHITE, |x, y| (x - 30.4).hypot(y - 28.7) < 20.3);
        let svg = vectorize(&disk, &options).unwrap();
        let found = attributes(&svg, "circle", "#ff0000", ["cx", "cy", "r"]);
        for (a, b) in found.into_iter().zip([30.4, 28.7, 20.3]) {
            assert!((a - b).abs() < 0.06, "{svg}");
        }

        let (sin, cos) = 0.5f64.sin_cos();
        let tilted = smooth(60, WHITE, |x, y| {
            let (x, y) = (x - 30.0, y - 30.0);
            ((x * cos + y * sin) / 24.0).hypot((y * cos - x * sin) / 11.0) < 1.0
        });
        let svg = vectorize(&tilted, &options).unwrap();
        let found = attributes(&svg, "ellipse", "#ff0000", ["cx", "cy", "rx", "ry"]);
        for (a, b) in found.into_iter().zip([30.0, 30.0, 24.0, 11.0]) {
            assert!((a - b).abs() < 0.06, "{svg}");
        }
        assert!(svg.contains("rotate(28."), "{svg}");

        let soft = smooth(60, WHITE, |x, y| {
            let (dx, dy) = ((x - 30.0).abs() - 14.0, (y - 30.0).abs() - 6.0);
            dx.max(0.0).hypot(dy.max(0.0)) < 8.0
        });
        let svg = vectorize(&soft, &options).unwrap();
        let found = attributes(&svg, "rect", "#ff0000", ["x", "y", "width", "height", "rx"]);
        for (a, b) in found.into_iter().zip([8.0, 16.0, 44.0, 28.0, 8.0]) {
            assert!((a - b).abs() < 0.15, "{svg}");
        }
    }

    #[test]
    fn a_boundary_written_twice_has_one_shape() {
        // Un anello trasparente attorno a un disco: il cerchio interno è scritto
        // come foro, quindi con archi, e l'esterno insieme a lui.
        let ring = smooth(60, [0; 4], |x, y| {
            let distance = (x - 30.0).hypot(y - 30.0);
            (12.0..24.0).contains(&distance)
        });
        let svg = path::absolute(&vectorize(&ring, &Options::default()).unwrap());
        assert_eq!(shapes(&svg), 1, "{svg}");
        assert_eq!(svg.matches('A').count(), 8, "{svg}");
    }

    #[test]
    fn noise_does_not_create_regions() {
        // Un disco rosso su bianco, con oscillazioni accanto al bordo.
        let noisy = image(80, 80, |x, y| {
            let (dx, dy) = (f64::from(x) - 39.5, f64::from(y) - 39.5);
            let gap = 25.0 - dx.hypot(dy);
            let wave = f64::from((x * 7 + y * 13) % 5) - 2.0;
            let wave = if gap.abs() < 7.0 { wave * 2.5 } else { 0.0 };
            let level = |inside: f64, outside: f64| {
                let t = (gap + 0.5).clamp(0.0, 1.0);
                (inside * t + outside * (1.0 - t) + wave).round() as u8
            };
            [
                level(200.0, 255.0),
                level(30.0, 255.0),
                level(40.0, 255.0),
                255,
            ]
        });
        let svg = vectorize(&noisy, &Options::default()).unwrap();
        assert_eq!(shapes(&svg), 2, "{svg}");
        assert!(svg.contains("#ffffff") && svg.contains("#c81e28"), "{svg}");
    }
}
