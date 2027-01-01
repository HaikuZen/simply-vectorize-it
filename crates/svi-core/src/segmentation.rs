//! Segmentazione di un'immagine e sue modifiche.
//!
//! La segmentazione si calcola una volta sola; le modifiche e i parametri del
//! disegno si applicano dopo. I bordi restano dove li mettono i colori di
//! partenza: ricolorare una regione non sposta il suo contorno.

use std::collections::BTreeMap;

use crate::color::{distance_sq, even_darks, perceptual};
use crate::gradient::{self, Gradient};
use crate::mixture::{Blend, blend, unblend};
use crate::palette::Indexed;
use crate::regions::{self, Regions};
use crate::topology;
use crate::{DETAILED, MIN_DETAILED_COLOR, MIN_PAINTED, PAINTED, PAINTED_DETAIL};
use crate::{Error, Options, RgbaImage, denoise, edge, fit, letters, merge, mixture, palette, svg};
use crate::{MAX_REGIONS, MIN_NOISY_COLOR, MIN_NOISY_MERGE, NOISY_COLOR, NOISY_MERGE};

/// Regioni e colori di un'immagine, pronti per uno o più disegni.
pub struct Segmentation {
    pixels: Vec<Blend>,
    /// Ampiezza degli artefatti JPEG.
    noise: f32,
    detail: Option<u8>,
    palette: Vec<[u8; 4]>,
    regions: Regions,
    gradients: Vec<Option<Gradient>>,
}

/// Modifiche alla segmentazione. Quelle vuote non cambiano nulla.
///
/// Le regioni vicine che finiscono per avere lo stesso colore si uniscono: per
/// unirne due basta dare a una il colore dell'altra. Una regione modificata perde
/// la sua sfumatura.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edits {
    /// Sostituisce la palette, con lo stesso numero di colori.
    pub palette: Option<Vec<[u8; 4]>>,
    /// Regioni a cui si assegna un altro colore della palette.
    pub regions: Vec<(u32, u16)>,
}

/// Immagine con artefatti JPEG o trame, già ripulita.
struct Noisy<'a> {
    raw: &'a [[u8; 4]],
    resolved: Vec<[u8; 4]>,
    /// Pixel da cui ognuno prende il colore: se stesso, lontano dai bordi.
    source: Vec<u32>,
    width: usize,
    height: usize,
    noise: f32,
    options: &'a Options,
}

type Divided = (Indexed, Regions, Option<u8>);

impl Noisy<'_> {
    /// Con il dettaglio richiesto o, se manca, con quello adatto all'immagine.
    fn divide_best(&self) -> Result<Divided, Error> {
        if let Some(detail) = self.options.detail {
            let flat = self.divide(0, None)?;
            return if detail == 0 {
                Ok(flat)
            } else {
                self.divide(detail, Some(&flat))
            };
        }
        let flat = self.divide(0, None)?;
        if self.raw.len() < MIN_PAINTED || self.misfit(&flat.0) < PAINTED {
            return Ok(flat);
        }
        // Se il dettaglio la rende troppo complessa, resta quella piatta.
        Ok(self.divide(PAINTED_DETAIL, Some(&flat)).unwrap_or(flat))
    }

    fn divide(&self, detail: u8, flat: Option<&Divided>) -> Result<Divided, Error> {
        let (width, height, options) = (self.width, self.height, self.options);
        let solid = |i: usize| self.source[i] == i as u32;
        let segment = |indexed: &mut _| regions::segment(indexed, width, height, options.min_area);
        let scale = 1.0 - (1.0 - DETAILED) * f32::from(detail) / 100.0;
        let same = (self.noise * NOISY_COLOR).max(MIN_NOISY_COLOR) * scale;
        let limit = (self.noise * NOISY_MERGE).max(MIN_NOISY_MERGE) * scale;

        let mut indexed = palette::build(&self.resolved, options.colors, same);
        let regions = segment(&mut indexed);
        if regions.areas.len() > 4 * MAX_REGIONS {
            return Err(Error::TooComplex);
        }
        let limit = f64::from(limit.powi(2));
        let mut merged = merge::merge(&regions, &mut indexed, &self.resolved, limit);
        if let Some((colors, regions, _)) = flat {
            let source = letters::Source {
                flat: regions,
                palette: &colors.palette,
                pixels: &self.resolved,
                solid: &solid,
            };
            letters::restore(&mut merged, &source);
            let own = palette::flatten(&merged, self.raw, solid);
            let same = self.noise.max(MIN_DETAILED_COLOR);
            indexed = palette::build(&own, options.colors, same);
        }
        let regions = segment(&mut indexed);
        if regions.areas.len() - 1 > MAX_REGIONS {
            return Err(Error::TooComplex);
        }
        palette::repaint(&mut indexed, self.raw, solid);
        Ok((indexed, regions, Some(detail)))
    }

    /// Scarto tra i pixel, lontano dai bordi, e il loro colore piatto, che quattro
    /// pixel su cinque non superano.
    fn misfit(&self, indexed: &Indexed) -> f32 {
        let even = |c: [u8; 4]| even_darks(perceptual(c));
        let palette: Vec<_> = indexed.palette.iter().map(|&c| even(c)).collect();
        let mut gaps: Vec<f32> = (0..self.raw.len())
            .step_by(self.raw.len().div_ceil(MAX_SAMPLES))
            .filter(|&i| self.source[i] == i as u32)
            .map(|i| {
                let flat = &palette[usize::from(indexed.pixels[i])];
                distance_sq(&even(self.resolved[i]), flat)
            })
            .collect();
        if gaps.is_empty() {
            return 0.0;
        }
        let most = gaps.len() * 4 / 5;
        gaps.select_nth_unstable_by(most, f32::total_cmp).1.sqrt()
    }
}

/// Pixel esaminati per distinguere un'immagine dipinta dalla grafica piatta.
const MAX_SAMPLES: usize = 1 << 16;

/// Risultato di [`Segmentation::draw`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing {
    pub svg: String,
    /// Per ogni regione di partenza, quella disegnata a cui appartiene.
    pub groups: Vec<u32>,
}

impl Segmentation {
    /// Usa, dei parametri, numero di colori, area minima e dettaglio.
    pub fn new(image: &RgbaImage, options: &Options) -> Result<Self, Error> {
        options.check()?;
        let (width, height) = (image.width as usize, image.height as usize);
        let raw = image.pixels.as_chunks::<4>().0;
        let mut pixels: Vec<Blend> = raw.iter().map(|&p| blend(p)).collect();
        let noise = denoise::estimate(&pixels, width, height);
        let (indexed, regions, detail);
        if noise > 0.0 {
            pixels = denoise::smooth(pixels, width, height, noise);
            let source = denoise::climb(&pixels, width, height, noise);
            let noisy = Noisy {
                raw,
                resolved: source
                    .iter()
                    .map(|&i| unblend(&pixels[i as usize]))
                    .collect(),
                source,
                width,
                height,
                noise,
                options,
            };
            (indexed, regions, detail) = noisy.divide_best()?;
        } else {
            let resolved = mixture::resolve(image);
            let mut flat = palette::build(&resolved, options.colors, palette::SAME_COLOR);
            regions = regions::segment(&mut flat, width, height, options.min_area);
            (indexed, detail) = (flat, None);
        }
        if regions.areas.len() - 1 > MAX_REGIONS {
            return Err(Error::TooComplex);
        }
        let gradients = gradient::find(&pixels, &indexed.palette, &regions, detail == Some(0));
        Ok(Self {
            pixels,
            noise,
            detail,
            palette: indexed.palette,
            regions,
            gradients,
        })
    }

    /// Dettaglio usato. `None` se l'immagine non ha artefatti né trame: lì il
    /// parametro non ha effetto.
    pub fn detail(&self) -> Option<u8> {
        self.detail
    }

    /// Regione di ogni pixel, riga per riga. Le regioni si contano da 1.
    pub fn labels(&self) -> &[u32] {
        &self.regions.labels
    }

    /// Indice nella palette di ogni regione; la posizione 0 non è usata.
    pub fn colors(&self) -> &[u16] {
        &self.regions.colors
    }

    /// Colori RGBA di partenza.
    pub fn palette(&self) -> &[[u8; 4]] {
        &self.palette
    }

    /// Disegna l'SVG. Dei parametri ignora quelli usati per dividere. A
    /// parità di ingresso il risultato è identico.
    pub fn draw(&self, edits: &Edits, options: &Options) -> Result<Drawing, Error> {
        options.check()?;
        let palette = edits.palette.as_ref().unwrap_or(&self.palette);
        let edited = if *edits == Edits::default() {
            None
        } else {
            let colors = self.edited_colors(edits, palette)?;
            Some(regions::regroup(&self.regions, &colors))
        };
        let (regions, groups) = match &edited {
            Some((regions, groups)) => (regions, groups.clone()),
            None => (
                &self.regions,
                (0..self.regions.colors.len() as u32).collect(),
            ),
        };
        let topology = topology::build(regions);
        let original = edited.as_ref().map(|_| topology::build(&self.regions));
        let curves = {
            let edges = edge::Edges::new(&self.pixels, &self.palette, &self.regions, self.noise);
            let (width, height) = (regions.width as u32, regions.height as u32);
            let original = original.as_ref().unwrap_or(&topology);
            fit::fit_all(
                &topology,
                original,
                &edges,
                width,
                height,
                options.tolerance,
            )
        };
        let gradients = if options.gradients {
            self.kept_gradients(regions, &groups, palette)
        } else {
            vec![None; regions.colors.len()]
        };
        let paints = svg::Paints {
            palette,
            gradients: &gradients,
        };
        let svg = svg::write(regions, &paints, &topology, &curves, options);
        Ok(Drawing { svg, groups })
    }

    /// Sfumatura delle regioni disegnate: resta a quelle che le modifiche non
    /// hanno unito né ricolorato.
    fn kept_gradients(
        &self,
        regions: &Regions,
        groups: &[u32],
        palette: &[[u8; 4]],
    ) -> Vec<Option<Gradient>> {
        let mut out = vec![None; regions.colors.len()];
        for (region, &group) in groups.iter().enumerate().skip(1) {
            let group = group as usize;
            let before = self.palette[usize::from(self.regions.colors[region])];
            let now = palette[usize::from(regions.colors[group])];
            let whole = regions.areas[group] == self.regions.areas[region];
            if whole && before == now {
                out[group] = self.gradients[region];
            }
        }
        out
    }

    /// Colore di ogni regione dopo le modifiche. Tra colori uguali vale il primo
    /// della palette, e i colori invisibili sono tutti uguali.
    fn edited_colors(&self, edits: &Edits, palette: &[[u8; 4]]) -> Result<Vec<u16>, Error> {
        if palette.len() != self.palette.len() {
            return Err(Error::InvalidEdit(
                "la palette ha un altro numero di colori",
            ));
        }
        let mut colors = self.regions.colors.clone();
        for &(region, color) in &edits.regions {
            if usize::from(color) >= palette.len() {
                return Err(Error::InvalidEdit("colore inesistente"));
            }
            match colors.get_mut(region as usize) {
                Some(slot) if region > 0 => *slot = color,
                _ => return Err(Error::InvalidEdit("regione inesistente")),
            }
        }
        let mut first = BTreeMap::new();
        let same: Vec<u16> = (0..)
            .zip(palette)
            .map(|(i, &c)| *first.entry(if c[3] == 0 { [0; 4] } else { c }).or_insert(i))
            .collect();
        for color in &mut colors[1..] {
            *color = same[usize::from(*color)];
        }
        Ok(colors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;

    /// Immagine grigia quadrata con una grana ripetibile.
    fn grainy(level: impl Fn(u32, u32) -> f64) -> RgbaImage {
        let mut seed = 7u32;
        let data = (0..200 * 200)
            .flat_map(|i| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let grain = f64::from((seed >> 16) % 9) - 4.0;
                let v = (level(i % 200, i / 200) + grain).round() as u8;
                [v, v, v, 255]
            })
            .collect();
        RgbaImage::new(200, 200, data, &Limits::default()).unwrap()
    }

    fn divided(image: &RgbaImage, detail: Option<u8>) -> Segmentation {
        let options = Options {
            detail,
            ..Options::default()
        };
        Segmentation::new(image, &options).unwrap()
    }

    #[test]
    fn detail_suits_the_image() {
        let waves = |x: u32, y: u32| (f64::from(x) / 23.0).sin() * (f64::from(y) / 31.0).cos();
        // Senza contorni netti la grana non si può stimare.
        let painted = grainy(|x, y| match x % 40 {
            0..5 => 8.0,
            _ => 120.0 + 90.0 * waves(x, y),
        });
        let flat = grainy(|x, y| if waves(x, y) > 0.0 { 200.0 } else { 40.0 });
        assert_eq!(divided(&painted, None).detail(), Some(PAINTED_DETAIL));
        assert_eq!(divided(&flat, None).detail(), Some(0));
        assert_eq!(divided(&flat, None).palette().len(), 2);

        let colors = |d| divided(&painted, Some(d)).palette().len();
        assert!(colors(0) < colors(30) && colors(30) <= colors(100));
    }
}
