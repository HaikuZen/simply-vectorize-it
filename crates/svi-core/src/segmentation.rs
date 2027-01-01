//! Segmentazione di un'immagine e sue modifiche.
//!
//! La segmentazione si calcola una volta sola; le modifiche e i parametri del
//! disegno si applicano dopo. I bordi restano dove li mettono i colori di
//! partenza: ricolorare una regione non sposta il suo contorno.

use std::collections::BTreeMap;

use crate::mixture::{Blend, blend, unblend};
use crate::regions::{self, Regions};
use crate::topology;
use crate::{Error, Options, RgbaImage, denoise, edge, fit, merge, mixture, palette, svg};
use crate::{MAX_REGIONS, MIN_NOISY_COLOR, MIN_NOISY_MERGE, NOISY_COLOR, NOISY_MERGE};

/// Regioni e colori di un'immagine, pronti per uno o più disegni.
pub struct Segmentation {
    pixels: Vec<Blend>,
    /// Ampiezza degli artefatti JPEG.
    noise: f32,
    palette: Vec<[u8; 4]>,
    regions: Regions,
}

/// Modifiche alla segmentazione. Quelle vuote non cambiano nulla.
///
/// Le regioni vicine che finiscono per avere lo stesso colore si uniscono: per
/// unirne due basta dare a una il colore dell'altra.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edits {
    /// Sostituisce la palette, con lo stesso numero di colori.
    pub palette: Option<Vec<[u8; 4]>>,
    /// Regioni a cui si assegna un altro colore della palette.
    pub regions: Vec<(u32, u16)>,
}

/// Risultato di [`Segmentation::draw`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing {
    pub svg: String,
    /// Per ogni regione di partenza, quella disegnata a cui appartiene.
    pub groups: Vec<u32>,
}

impl Segmentation {
    /// Usa, dei parametri, il numero di colori e l'area minima.
    pub fn new(image: &RgbaImage, options: &Options) -> Result<Self, Error> {
        options.check()?;
        let (width, height) = (image.width as usize, image.height as usize);
        let raw = image.pixels.as_chunks::<4>().0;
        let mut pixels: Vec<Blend> = raw.iter().map(|&p| blend(p)).collect();
        let noise = denoise::estimate(&pixels, width, height);
        let mut indexed;
        let mut regions;
        if noise > 0.0 {
            pixels = denoise::smooth(pixels, width, height, noise);
            let source = denoise::climb(&pixels, width, height, noise);
            let resolved: Vec<[u8; 4]> = source
                .iter()
                .map(|&i| unblend(&pixels[i as usize]))
                .collect();
            let same = (noise * NOISY_COLOR).max(MIN_NOISY_COLOR);
            indexed = palette::build(&resolved, options.colors, same);
            regions = regions::segment(&mut indexed, width, height, options.min_area);
            if regions.areas.len() > 4 * MAX_REGIONS {
                return Err(Error::TooComplex);
            }
            let limit = (noise * NOISY_MERGE).max(MIN_NOISY_MERGE).powi(2);
            merge::merge(&regions, &mut indexed, &resolved, f64::from(limit));
            regions = regions::segment(&mut indexed, width, height, options.min_area);
            palette::repaint(&mut indexed, raw, |i| source[i] == i as u32);
        } else {
            let resolved = mixture::resolve(image);
            indexed = palette::build(&resolved, options.colors, palette::SAME_COLOR);
            regions = regions::segment(&mut indexed, width, height, options.min_area);
        }
        if regions.areas.len() - 1 > MAX_REGIONS {
            return Err(Error::TooComplex);
        }
        Ok(Self {
            pixels,
            noise,
            palette: indexed.palette,
            regions,
        })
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

    /// Disegna l'SVG. Dei parametri ignora numero di colori e area minima. A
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
        let svg = svg::write(regions, palette, &topology, &curves, options);
        Ok(Drawing { svg, groups })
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
