//! Segmentazione di un'immagine e sue modifiche.
//!
//! La segmentazione si calcola una volta sola; le modifiche e i parametri del
//! disegno si applicano dopo. I bordi restano dove li mettono i colori di
//! partenza: ricolorare una regione non sposta il suo contorno.

use std::collections::BTreeMap;

use crate::color::{distance_sq, even_darks, perceptual};
use crate::fusion::{self, Fusion};
use crate::gradient::{self, Found, Gradient, Tints};
use crate::hatch::Crowded;
use crate::mixture::{Blend, blend, unblend};
use crate::palette::{Indexed, Tally};
use crate::plotter::{self, PlotStats};
use crate::regions::{self, Regions};
use crate::topology;
use crate::{DETAILED, MIN_DETAILED_COLOR, MIN_PAINTED, PAINTED, PAINTED_DETAIL, simplicity};
use crate::{
    Error, Options, RgbaImage, crop, denoise, edge, fit, halo, ink, letters, merge, mixture,
    palette, paper, print, svg,
};
use crate::{MAX_REGIONS, MIN_NOISY_COLOR, MIN_NOISY_MERGE, NOISY_COLOR, NOISY_MERGE};

/// Regioni e colori di un'immagine, pronti per uno o più disegni.
pub struct Segmentation {
    pixels: Vec<Blend>,
    /// Ampiezza degli artefatti JPEG.
    noise: f32,
    detail: Option<u8>,
    /// Il foglio di una foto è stato trovato.
    on_paper: bool,
    /// Lato, in pixel delle regioni, di un pixel dell'immagine.
    scale: usize,
    palette: Vec<[u8; 4]>,
    regions: Regions,
    found: Found,
    fusion: Fusion,
}

/// Modifiche alla segmentazione. Quelle vuote non cambiano nulla.
///
/// Le regioni vicine che finiscono per avere lo stesso colore si uniscono: per
/// unirne due basta dare a una il colore dell'altra. Una regione modificata perde
/// la sua sfumatura, e quelle fuse con lei tornano separate.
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
    tally: Tally,
    /// Pixel da cui ognuno prende il colore: se stesso, lontano dai bordi.
    source: Vec<u32>,
    width: usize,
    height: usize,
    noise: f32,
    options: &'a Options,
}

/// Divisione piatta e sua scala.
type Drawn = (Divided, usize);
type Divided = (Indexed, Regions, Option<u8>);

impl Noisy<'_> {
    /// Con il dettaglio richiesto o, se manca, con quello adatto all'immagine.
    fn divide_best(&self) -> Result<Divided, Error> {
        if let Some(detail) = self.options.detail {
            let flat = self.divide(0, None)?;
            return if detail == 0 {
                Ok(self.print(&flat.0).unwrap_or(flat))
            } else {
                self.divide(detail, Some(&flat))
            };
        }
        let flat = self.divide(0, None)?;
        if self.raw.len() < MIN_PAINTED || !self.painted(&flat.0) {
            return Ok(self.print(&flat.0).unwrap_or(flat));
        }
        // Se il dettaglio la rende troppo complessa, resta quella piatta.
        Ok(self.divide(PAINTED_DETAIL, Some(&flat)).unwrap_or(flat))
    }

    /// Il disegno di un foglio fotografato, nei suoi inchiostri. Con un tratteggio
    /// fitto la divisione ha lati doppi.
    fn divide_drawing(&self, crowded: Option<Crowded>) -> Result<Drawn, Error> {
        let flat = self.divide(0, None)?;
        let solid = |i: usize| self.source[i] == i as u32;
        let (width, height) = (self.width, self.height);
        let most = self.options.colors.map(usize::from);
        // Se a dimensione doppia è troppo complesso, resta quella della foto.
        for crowded in [crowded, None] {
            let print = print::separate(self.raw, &flat.0, solid, width, height, most, crowded);
            let Some((mut indexed, scale)) = print else {
                return Ok((flat, 1));
            };
            // I fori di un tratteggio sono più piccoli di una macchia: il lato, non l'area.
            let least = self.options.min_area.saturating_mul(scale as u32);
            let regions = regions::segment(&mut indexed, width * scale, height * scale, least);
            if regions.areas.len() - 1 <= MAX_REGIONS {
                return Ok(((indexed, regions, Some(0)), scale));
            }
        }
        Err(Error::TooComplex)
    }

    /// Una stampa a pochi inchiostri, divisa in quelli. Non se il numero di colori
    /// è scelto dall'utente.
    fn print(&self, flat: &Indexed) -> Option<Divided> {
        if self.options.colors.is_some() {
            return None;
        }
        let (width, height) = (self.width, self.height);
        let solid = |i: usize| self.source[i] == i as u32;
        let mut indexed = print::divide(self.raw, flat, solid, width, height)?;
        let regions = regions::segment(&mut indexed, width, height, self.options.min_area);
        (regions.areas.len() - 1 <= MAX_REGIONS).then_some((indexed, regions, Some(0)))
    }

    fn divide(&self, detail: u8, flat: Option<&Divided>) -> Result<Divided, Error> {
        let (width, height, options) = (self.width, self.height, self.options);
        let solid = |i: usize| self.source[i] == i as u32;
        let segment = |indexed: &mut _| regions::segment(indexed, width, height, options.min_area);
        let scale = 1.0 - (1.0 - DETAILED) * f32::from(detail) / 100.0;
        let same = (self.noise * NOISY_COLOR).max(MIN_NOISY_COLOR) * scale;
        let limit = (self.noise * NOISY_MERGE).max(MIN_NOISY_MERGE) * scale;

        let mut indexed = self.tally.build(options.colors, same);
        let regions = segment(&mut indexed);
        if regions.areas.len() > 4 * MAX_REGIONS {
            return Err(Error::TooComplex);
        }
        let limit = f64::from(limit.powi(2));
        let mut merged = merge::merge(
            &regions,
            &mut indexed,
            &self.resolved,
            limit,
            simplicity(Some(detail)),
        );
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
        let mut regions = segment(&mut indexed);
        if halo::absorb(&regions, &mut indexed) {
            regions = segment(&mut indexed);
        }
        if regions.areas.len() - 1 > MAX_REGIONS {
            return Err(Error::TooComplex);
        }
        palette::repaint(&mut indexed, self.raw, solid);
        if flat.is_none() {
            let image = ink::Image {
                raw: self.raw,
                resolved: &self.resolved,
                solid: &solid,
                fixed: options.colors.is_some(),
            };
            ink::clean(&mut indexed, regions, &image);
            indexed.compact();
            regions = segment(&mut indexed);
        }
        Ok((indexed, regions, Some(detail)))
    }

    /// Dice se le zone piatte descrivono male l'immagine, o almeno la sua parte
    /// colorata: uno sfondo uniforme nasconde le sfumature di ciò che contiene.
    fn painted(&self, flat: &Indexed) -> bool {
        let misfit = self.misfit(flat);
        misfit >= PAINTED || misfit >= MIN_SHADED && self.shaded() >= SHADED
    }

    /// Quota dei pixel che cambiano piano, tra tutti quelli che cambiano.
    fn shaded(&self) -> f32 {
        let (w, h) = (self.width, self.height);
        let even = |c: [u8; 4]| even_darks(perceptual(c));
        let colors: Vec<_> = self.resolved.iter().map(|&c| even(c)).collect();
        let (mut slow, mut sharp) = (0u32, 0u32);
        for y in 0..h.saturating_sub(STRIDE) {
            for x in 0..w.saturating_sub(STRIDE) {
                let i = y * w + x;
                let gap = |j: usize| distance_sq(&colors[i], &colors[j]);
                let change = gap(i + STRIDE).max(gap(i + STRIDE * w)).sqrt();
                sharp += u32::from(change > MAX_SLOPE);
                slow += u32::from(change > MIN_SLOPE && change <= MAX_SLOPE);
            }
        }
        slow as f32 / (slow + sharp).max(1) as f32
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

/// Colori massimi di un disegno per plotter, foglio compreso, se non sono indicati.
const MAX_PENS: u16 = 8;
/// Anche la carta più liscia ha una grana.
const MIN_PAPER_NOISE: f32 = 0.01;
/// Pixel esaminati per distinguere un'immagine dipinta dalla grafica piatta.
const MAX_SAMPLES: usize = 1 << 16;
/// Un'immagine in cui il colore cambia soprattutto piano è dipinta anche se le zone
/// piatte la descrivono meglio di così, ma non del tutto: due tinte simili vicine
/// sembrano un passaggio graduale.
const SHADED: f32 = 0.45;
const MIN_SHADED: f32 = 0.007;
/// Differenze di colore di un passaggio graduale, a questa distanza in pixel.
const MIN_SLOPE: f32 = 0.01;
const MAX_SLOPE: f32 = 0.08;
const STRIDE: usize = 8;

/// Risultato di [`Segmentation::draw`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing {
    pub svg: String,
    /// Per ogni regione di partenza, quella disegnata a cui appartiene.
    pub groups: Vec<u32>,
    /// Lunghezza e alzate, solo con [`Options::plotter`].
    pub plot: Option<PlotStats>,
}

impl Segmentation {
    /// Usa, dei parametri, numero di colori, area minima, dettaglio, carta e se il
    /// disegno è per un plotter: allora, se non sono indicati, il dettaglio è zero e i
    /// colori sono pochi, perché ognuno è una penna da cambiare.
    pub fn new(image: &RgbaImage, options: &Options) -> Result<Self, Error> {
        options.check()?;
        if options.plotter.is_none() {
            return Self::divide(image, options);
        }
        let mut options = Options {
            detail: options.detail.or(Some(0)),
            ..options.clone()
        };
        let first = Self::divide(image, &options)?;
        let mut used = first.regions.colors[1..].to_vec();
        used.sort_unstable();
        used.dedup();
        if options.colors.is_some() || used.len() <= usize::from(MAX_PENS) {
            return Ok(first);
        }
        options.colors = Some(MAX_PENS);
        Self::divide(image, &options)
    }

    fn divide(image: &RgbaImage, options: &Options) -> Result<Self, Error> {
        let (width, height) = (image.width as usize, image.height as usize);
        let sheet = options.paper.then(|| paper::clean(image)).flatten();
        let raw = match &sheet {
            Some((pixels, _)) => pixels,
            None => image.pixels.as_chunks::<4>().0,
        };
        let mut pixels: Vec<Blend> = raw.iter().map(|&p| blend(p)).collect();
        let mut noise = denoise::estimate(&pixels, width, height);
        if sheet.is_some() {
            noise = noise.max(MIN_PAPER_NOISE);
        }
        let (indexed, regions, detail);
        let mut scale = 1;
        if noise > 0.0 {
            pixels = denoise::smooth(pixels, width, height, noise);
            let source = denoise::climb(&pixels, width, height, noise);
            let resolved: Vec<[u8; 4]> = source
                .iter()
                .map(|&i| unblend(&pixels[i as usize]))
                .collect();
            let noisy = Noisy {
                raw,
                tally: Tally::new(&resolved),
                resolved,
                source,
                width,
                height,
                noise,
                options,
            };
            (indexed, regions, detail) = if let Some((_, crowded)) = &sheet {
                let (divided, sides) = noisy.divide_drawing(crowded.clone())?;
                scale = sides;
                divided
            } else {
                noisy.divide_best()?
            };
            if scale == 2 {
                pixels = crop::double(&pixels, width, height);
            }
        } else {
            let resolved = mixture::resolve(image);
            let mut flat = palette::build(&resolved, options.colors, palette::SAME_COLOR);
            regions = regions::segment(&mut flat, width, height, options.min_area);
            (indexed, detail) = (flat, None);
        }
        if regions.areas.len() - 1 > MAX_REGIONS {
            return Err(Error::TooComplex);
        }
        let tints = match detail {
            None => Tints::Clean,
            Some(0) => Tints::Noisy,
            Some(_) => Tints::Painted,
        };
        let (found, fusion) = if sheet.is_some() {
            // Un'ombra rimasta non è una sfumatura del disegno.
            (
                Found::flat(regions.colors.len()),
                Fusion::none(regions.colors.len()),
            )
        } else {
            let found = gradient::find(&pixels, &indexed.palette, &regions, tints);
            let fusion = fusion::fuse(&pixels, &indexed.palette, &regions, &found, tints);
            (found, fusion)
        };
        Ok(Self {
            pixels,
            noise,
            detail,
            on_paper: sheet.is_some(),
            scale,
            palette: indexed.palette,
            regions,
            found,
            fusion,
        })
    }

    /// Dettaglio usato. `None` se l'immagine non ha artefatti né trame: lì il
    /// parametro non ha effetto.
    pub fn detail(&self) -> Option<u8> {
        self.detail
    }

    /// Dice se con [`Options::paper`] il foglio è stato trovato. Altrimenti
    /// l'immagine è convertita come al solito.
    pub fn on_paper(&self) -> bool {
        self.on_paper
    }

    /// Lato di un pixel dell'immagine in [`Self::labels`]: 2 per un disegno su
    /// carta a tratteggio fitto, altrimenti 1.
    pub fn scale(&self) -> u32 {
        self.scale as u32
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
        let colors = self.edited_colors(edits, palette)?;
        let roots = if options.gradients {
            self.kept_fusions(&colors, palette)
        } else {
            (0..colors.len() as u32).collect()
        };
        let fused = (0..).zip(&roots).any(|(r, &root)| r != root);
        let edited = (fused || *edits != Edits::default()).then(|| {
            // Le regioni fuse hanno una chiave propria, le altre il colore.
            let mut keys: Vec<u32> = colors.iter().map(|&c| u32::from(c)).collect();
            for (region, &root) in roots.iter().enumerate() {
                if root as usize != region {
                    let key = palette.len() as u32 + root;
                    keys[region] = key;
                    keys[root as usize] = key;
                }
            }
            regions::regroup(&self.regions, &colors, &keys)
        });
        let (regions, groups) = match &edited {
            Some((regions, groups)) => (regions, groups.clone()),
            None => (
                &self.regions,
                (0..self.regions.colors.len() as u32).collect(),
            ),
        };
        let closed = options.plotter.as_ref().and_then(|plotter| {
            let (colors, keys) = plotter::closed_holes(regions, palette, plotter)?;
            let (closed, moved) = regions::regroup(regions, &colors, &keys);
            let groups: Vec<u32> = groups.iter().map(|&g| moved[g as usize]).collect();
            Some((closed, groups))
        });
        let (regions, groups) = match &closed {
            Some((regions, groups)) => (regions, groups.clone()),
            None => (regions, groups),
        };
        let topology = topology::build(regions);
        let original =
            (edited.is_some() || closed.is_some()).then(|| topology::build(&self.regions));
        let curves = {
            let edges = edge::Edges::new(&self.pixels, &self.palette, &self.regions, self.noise)
                .simplified(simplicity(self.detail));
            let (width, height) = (regions.width as u32, regions.height as u32);
            let original = original.as_ref().unwrap_or(&topology);
            fit::fit_all(
                &topology,
                original,
                &edges,
                width,
                height,
                options.tolerance * self.scale as f64,
            )
        };
        if let Some(plotter) = &options.plotter {
            let (svg, stats) = plotter::draw(
                regions,
                palette,
                &topology,
                &curves,
                plotter,
                options.precision,
            );
            return Ok(Drawing {
                svg,
                groups,
                plot: Some(stats),
            });
        }
        let gradients = if options.gradients {
            self.kept_gradients(regions, &groups, &roots, palette)
        } else {
            vec![None; regions.colors.len()]
        };
        let paints = svg::Paints {
            palette,
            gradients: &gradients,
        };
        let svg = svg::write(regions, &paints, &topology, &curves, options, self.scale);
        Ok(Drawing {
            svg,
            groups,
            plot: None,
        })
    }

    /// Radici delle fusioni senza regioni ricolorate; le altre si sciolgono.
    fn kept_fusions(&self, colors: &[u16], palette: &[[u8; 4]]) -> Vec<u32> {
        let roots = &self.fusion.roots;
        let mut whole = vec![true; roots.len()];
        for (region, &root) in roots.iter().enumerate().skip(1) {
            let before = self.palette[usize::from(self.regions.colors[region])];
            whole[root as usize] &= palette[usize::from(colors[region])] == before;
        }
        let keep = |(region, &root): (u32, &u32)| if whole[root as usize] { root } else { region };
        (0..).zip(roots).map(keep).collect()
    }

    /// Sfumatura delle regioni disegnate: resta a quelle che le modifiche non
    /// hanno unito né ricolorato.
    fn kept_gradients(
        &self,
        regions: &Regions,
        groups: &[u32],
        roots: &[u32],
        palette: &[[u8; 4]],
    ) -> Vec<Option<Gradient>> {
        let mut out = vec![None; regions.colors.len()];
        for (region, &group) in groups.iter().enumerate().skip(1) {
            let group = group as usize;
            if roots[region] as usize != region {
                out[group].clone_from(&self.fusion.gradients[roots[region] as usize]);
                continue;
            }
            let before = self.palette[usize::from(self.regions.colors[region])];
            let now = palette[usize::from(regions.colors[group])];
            let whole = regions.areas[group] == self.regions.areas[region];
            if whole && before == now {
                out[group] = self.found.gradients[region].clone();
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

        // Un disco sfumato su un fondo uniforme molto più esteso.
        let disc = |shade: f64| {
            divided(
                &grainy(|x, y| {
                    let r = f64::from(x).hypot(f64::from(y));
                    let inside = 200.0 - shade * r - if x % 20 == 0 { 30.0 } else { 0.0 };
                    if r < 130.0 { inside } else { 250.0 }
                }),
                None,
            )
            .detail()
        };
        assert_eq!(disc(1.2), Some(PAINTED_DETAIL));
        assert_eq!(disc(0.0), Some(0));

        let colors = |d| divided(&painted, Some(d)).palette().len();
        assert!(colors(0) < colors(30) && colors(30) <= colors(100));
    }

    #[test]
    fn simpler_outlines_have_fewer_nodes() {
        assert_eq!([None, Some(0), Some(100)].map(simplicity), [0.0; 3]);
        assert_eq!([Some(1), Some(70)].map(simplicity), [1.0; 2]);
        assert!((0.1..0.9).contains(&simplicity(Some(85))));

        // Le stesse regioni, disegnate con e senza semplificare.
        let waves = |x: u32, y: u32| (f64::from(x) / 23.0).sin() * (f64::from(y) / 31.0).cos();
        let image = grainy(|x, y| match x % 40 {
            0..5 => 8.0,
            _ => 120.0 + 90.0 * waves(x, y),
        });
        let mut parts = divided(&image, Some(70));
        let mut nodes = || {
            let options = Options::default();
            let svg = parts.draw(&Edits::default(), &options).unwrap().svg;
            parts.detail = Some(100);
            crate::path::absolute(&svg).matches(['L', 'C']).count()
        };
        let (simple, full) = (nodes(), nodes());
        assert!(simple * 10 < full * 9, "{simple} {full}");
    }
}
