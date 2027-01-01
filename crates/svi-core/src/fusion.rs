//! Fusione delle fasce di una stessa sfumatura.
//!
//! La divisione in regioni spezza un passaggio graduale in fasce. Due regioni
//! vicine diventano una sola se un'unica sfumatura, con più colori lungo una
//! direzione, le descrive quasi bene quanto le due separate.

use std::collections::BTreeMap;

use crate::fit::point;
use crate::gradient::{Found, Gradient, RIM, SHARP, Sums, dot};
use crate::mixture::{Blend, blend, distance, unblend};
use crate::regions::Regions;

/// Salto medio lungo il confine, come distanza RGB, oltre il quale due regioni
/// non sono fasce della stessa sfumatura.
const MAX_JUMP: f64 = 25.0 / 255.0;
/// Lo stesso per la grafica piatta con artefatti JPEG, che nascondono se una
/// regione piccola è uniforme.
const MAX_NOISY_JUMP: f64 = 16.0 / 255.0;
/// Errore quadratico per pixel concesso alla sfumatura comune: in proporzione a
/// quello di partenza, più una parte fissa che non si vede.
const WORSE: f64 = 1.2;
const UNSEEN: f64 = 12.0 / (255.0 * 255.0);
/// I confini che restano si controllano a tratti, uno per zona di questo lato, se
/// hanno abbastanza pixel: l'errore medio non rivela un gradino nuovo verso una
/// regione rimasta fuori. Il salto di colore può crescere di poco, o in proporzione
/// alla grana delle regioni, che lo nasconde. Quelli già visibili non contano.
const ZONE: usize = 32;
const MIN_LENGTH: f64 = 6.0;
const MAX_STEP: f64 = 5.0 / 255.0;
const GRAIN: f64 = 1.5;
/// Una coppia con meno pixel non basta a stimare una sfumatura.
const MIN_PIXELS: usize = 30;
/// Pixel esaminati per ogni coppia.
const MAX_SAMPLES: usize = 2000;
/// Colori di una sfumatura, e riduzione dell'errore che ne giustifica uno in più.
const MAX_STOPS: usize = 8;
const WORTH: f64 = 0.93;
/// Legame tra i colori vicini di una sfumatura, in pixel. Le immagini pulite ne
/// fanno a meno.
const TIE: f64 = 0.1;

/// Regioni da disegnare come una sola.
pub struct Fusion {
    /// Per ogni regione, quella che dà il nome al suo gruppo: se stessa se è sola.
    pub roots: Vec<u32>,
    /// Sfumatura comune di ogni gruppo con più regioni, alla sua radice.
    pub gradients: Vec<Option<Gradient>>,
}

type Sample = ([f64; 2], [f64; 3]);

/// Tratto del confine tra due regioni in una zona dell'immagine.
#[derive(Default)]
struct Seam {
    between: [u32; 2],
    /// Centro del tratto e salto di colore medio; somme finché si raccolgono.
    at: [f64; 2],
    jump: f64,
    length: f64,
}

struct Field<'a> {
    /// [`TIE`], oppure zero.
    tie: f64,
    pixels: &'a [Blend],
    width: usize,
    /// Colore uniforme e sfumatura propria di ogni regione.
    flat: Vec<[f64; 3]>,
    own: &'a [Option<Gradient>],
    /// Pixel di ogni gruppo lontani dai bordi netti.
    inside: Vec<Vec<u32>>,
    seams: Vec<Seam>,
    /// Tratti di confine di ogni gruppo.
    around: Vec<Vec<u32>>,
    /// Errore quadratico con i colori di partenza.
    error: Vec<f64>,
    roots: Vec<u32>,
    gradients: Vec<Option<Gradient>>,
}

/// Tinte piatte da non scambiare per una sfumatura, anche se sono simili.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tints {
    /// Immagine dipinta: non ce ne sono.
    Painted,
    Clean,
    /// Disegno con artefatti JPEG.
    Noisy,
}

pub fn fuse(
    pixels: &[Blend],
    palette: &[[u8; 4]],
    regions: &Regions,
    found: &Found,
    tints: Tints,
) -> Fusion {
    let (w, h) = (regions.width, regions.height);
    let labels = &regions.labels;
    let count = regions.colors.len();
    let colors: Vec<Blend> = palette.iter().map(|&c| blend(c)).collect();
    let flat = |r: u32| &colors[usize::from(regions.colors[r as usize])];
    let mut field = Field {
        tie: if tints == Tints::Clean { 0.0 } else { TIE },
        pixels,
        width: w,
        flat: (0..count as u32)
            .map(|r| [0, 1, 2].map(|k| f64::from(flat(r)[k])))
            .collect(),
        own: &found.gradients,
        inside: vec![Vec::new(); count],
        seams: Vec::new(),
        around: vec![Vec::new(); count],
        error: vec![0.0; count],
        roots: (0..count as u32).collect(),
        gradients: vec![None; count],
    };
    let mut seams: BTreeMap<(u32, u32, usize), Seam> = BTreeMap::new();
    for i in 0..labels.len() {
        let (x, y, own) = (i % w, i / w, labels[i]);
        let at = field.at(i);
        let after = [(x + 1 < w).then_some(i + 1), (y + 1 < h).then_some(i + w)];
        let before = [(x > 0).then(|| i - 1), (y > 0).then(|| i - w)];
        for other in after.into_iter().flatten().map(|j| labels[j]) {
            if other != own {
                let (a, b) = (own.min(other), own.max(other));
                let seam = seams.entry((a, b, y / ZONE * w + x / ZONE)).or_default();
                seam.between = [a, b];
                (0..2).for_each(|k| seam.at[k] += at[k]);
                seam.jump += gap(field.color(a, at), field.color(b, at));
                seam.length += 1.0;
            }
        }
        let sharp = after.into_iter().chain(before).flatten().any(|j| {
            let other = labels[j];
            other != own && distance(flat(own), flat(other)) > SHARP
        });
        if !sharp && flat(own)[3] >= 1.0 && pixels[i][3] >= 1.0 {
            field.inside[own as usize].push(i as u32);
            let (at, c) = field.sample(i);
            field.error[own as usize] += gap_sq(field.color(own, at), c);
        }
    }

    let mut borders: BTreeMap<[u32; 2], (f64, f64)> = BTreeMap::new();
    for mut seam in seams.into_values() {
        let border = borders.entry(seam.between).or_default();
        border.0 += seam.jump;
        border.1 += seam.length;
        if seam.length >= MIN_LENGTH {
            seam.at = seam.at.map(|v| v / seam.length);
            let [a, b] = seam.between;
            seam.jump = gap(field.color(a, seam.at), field.color(b, seam.at));
            for r in seam.between {
                field.around[r as usize].push(field.seams.len() as u32);
            }
            field.seams.push(seam);
        }
    }
    let limit = if tints == Tints::Noisy {
        MAX_NOISY_JUMP
    } else {
        MAX_JUMP
    };
    let solid = |r: u32| flat(r)[3] >= 1.0;
    let varied = |r: u32| found.gradients[r as usize].is_some();
    let even = |r: u32| found.even[r as usize];
    let mut pairs: Vec<(f64, u32, u32)> = borders
        .into_iter()
        .map(|([a, b], (sum, length))| (sum / length, a, b))
        .filter(|&(jump, a, b)| {
            // Una tinta uniforme si unisce solo a una sfumatura evidente.
            let apart = tints != Tints::Painted && (even(a) && !varied(b) || even(b) && !varied(a));
            jump < limit && solid(a) && solid(b) && !apart
        })
        .collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    // Un gruppo cresciuto può accogliere regioni che prima aveva respinto.
    for _ in 0..2 {
        for &(_, a, b) in &pairs {
            field.join(a, b);
        }
    }
    let roots = (0..count as u32).map(|r| field.root(r)).collect();
    Fusion {
        roots,
        gradients: field.gradients,
    }
}

impl Field<'_> {
    fn at(&self, i: usize) -> [f64; 2] {
        [(i % self.width) as f64 + 0.5, (i / self.width) as f64 + 0.5]
    }

    fn sample(&self, i: usize) -> Sample {
        let color = &self.pixels[i];
        (self.at(i), [0, 1, 2].map(|k| f64::from(color[k])))
    }

    fn color(&self, region: u32, at: [f64; 2]) -> [f64; 3] {
        match &self.own[region as usize] {
            Some(gradient) => gradient.color(at),
            None => self.flat[region as usize],
        }
    }

    /// Colore di un gruppo con le fusioni già fatte.
    fn paint(&self, root: u32, at: [f64; 2]) -> [f64; 3] {
        match &self.gradients[root as usize] {
            Some(gradient) => gradient.color(at),
            None => self.color(root, at),
        }
    }

    fn root(&mut self, mut r: u32) -> u32 {
        while self.roots[r as usize] != r {
            let parent = self.roots[r as usize];
            self.roots[r as usize] = self.roots[parent as usize];
            r = parent;
        }
        r
    }

    /// Unisce i gruppi di due regioni, se una sfumatura comune basta.
    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        // La radice è la regione più bassa.
        let (a, b) = (a.min(b) as usize, a.max(b) as usize);
        let total = self.inside[a].len() + self.inside[b].len();
        if a == b || total < MIN_PIXELS {
            return;
        }
        let samples: Vec<Sample> = self.inside[a]
            .iter()
            .chain(&self.inside[b])
            .step_by(total.div_ceil(MAX_SAMPLES))
            .map(|&i| self.sample(i as usize))
            .collect();
        let Some(gradient) = common(&samples, self.tie) else {
            return;
        };
        if ![a, b].into_iter().all(|r| self.fits(r, &gradient)) {
            return;
        }
        let Some(around) = self.around(a as u32, b as u32, &gradient) else {
            return;
        };
        let (mut large, mut small) = (
            std::mem::take(&mut self.inside[a]),
            std::mem::take(&mut self.inside[b]),
        );
        if large.len() < small.len() {
            std::mem::swap(&mut large, &mut small);
        }
        large.extend(small);
        self.inside[a] = large;
        self.around[a] = around;
        self.around[b] = Vec::new();
        // Resta l'errore di partenza: così più fusioni non lo accumulano.
        self.error[a] += self.error[b];
        self.gradients[a] = Some(gradient);
        self.gradients[b] = None;
        self.roots[b] = a as u32;
    }

    /// Tratti di confine dei due gruppi uniti, se nessuno diventa un gradino.
    fn around(&mut self, a: u32, b: u32, gradient: &Gradient) -> Option<Vec<u32>> {
        let mut around = Vec::new();
        let pixels = self.inside[a as usize].len() + self.inside[b as usize].len();
        let grain = ((self.error[a as usize] + self.error[b as usize]) / pixels as f64).sqrt();
        let step = MAX_STEP.max(grain * GRAIN);
        for group in [a, b] {
            for i in 0..self.around[group as usize].len() {
                let seam = self.around[group as usize][i];
                let [p, q] = self.seams[seam as usize].between.map(|r| self.root(r));
                let other = if p == group { q } else { p };
                // I confini interni spariscono.
                if other == a || other == b {
                    continue;
                }
                let Seam { at, jump, .. } = self.seams[seam as usize];
                if jump < MAX_JUMP && gap(gradient.color(at), self.paint(other, at)) > jump + step {
                    return None;
                }
                around.push(seam);
            }
        }
        Some(around)
    }

    fn fits(&self, group: usize, gradient: &Gradient) -> bool {
        let inside = &self.inside[group];
        if inside.is_empty() {
            return true;
        }
        let step = inside.len().div_ceil(MAX_SAMPLES / 2);
        let (mut error, mut count) = (0.0, 0.0);
        for &i in inside.iter().step_by(step) {
            let (at, color) = self.sample(i as usize);
            error += gap_sq(gradient.color(at), color);
            count += 1.0;
        }
        error / count <= self.error[group] / inside.len() as f64 * WORSE + UNSEEN
    }
}

fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    gap_sq(a, b).sqrt()
}

fn gap_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [0, 1, 2].map(|k| a[k] - b[k]);
    dot(d, d)
}

/// Sfumatura ai minimi quadrati, con il numero di colori che serve.
fn common(samples: &[Sample], tie: f64) -> Option<Gradient> {
    let mut sums = Sums::default();
    for &(at, color) in samples {
        sums.add(at, color);
    }
    let slope = sums.slope(0.0)?;
    let along: Vec<f64> = samples.iter().map(|(at, _)| slope.along(*at)).collect();
    let low = along.iter().copied().fold(f64::INFINITY, f64::min) - RIM;
    let high = along.iter().copied().fold(f64::NEG_INFINITY, f64::max) + RIM;
    let at: Vec<f64> = along.iter().map(|t| (t - low) / (high - low)).collect();
    let mut best: Option<(Vec<[f64; 3]>, f64)> = None;
    for stops in 2..=MAX_STOPS {
        let found = profile(samples, &at, stops, tie);
        if best.as_ref().is_none_or(|b| found.1 < b.1 * WORTH) {
            best = Some(found);
        }
    }
    let (best, _) = best?;
    let colors = best.iter().map(|c| {
        let [r, g, b] = c.map(|v| v as f32);
        let [r, g, b, _] = unblend(&[r, g, b, 1.0]);
        [r, g, b]
    });
    Some(Gradient {
        ends: [low, high].map(|t| {
            let [x, y] = slope.at(t);
            point(x, y)
        }),
        colors: colors.collect(),
    })
}

/// Profilo lineare a tratti con `stops` colori equidistanti, e il suo errore.
fn profile(samples: &[Sample], at: &[f64], stops: usize, tie: f64) -> (Vec<[f64; 3]>, f64) {
    let place = |t: f64| {
        let t = t * (stops - 1) as f64;
        let i = (t as usize).min(stops - 2);
        (i, t - i as f64)
    };
    // Equazioni normali, tridiagonali. Ogni colore è legato appena a quelli
    // accanto: da solo, in un tratto senza pixel, diventerebbe nero. Il termine
    // fisso evita divisioni per zero.
    let (mut main, mut side) = (vec![1e-6 + 2.0 * tie; stops], vec![-tie; stops]);
    (main[0], main[stops - 1]) = (1e-6 + tie, 1e-6 + tie);
    let mut out = vec![[0.0; 3]; stops];
    for (&t, (_, color)) in at.iter().zip(samples) {
        let (i, f) = place(t);
        main[i] += (1.0 - f) * (1.0 - f);
        main[i + 1] += f * f;
        side[i] += f * (1.0 - f);
        for k in 0..3 {
            out[i][k] += (1.0 - f) * color[k];
            out[i + 1][k] += f * color[k];
        }
    }
    for i in 1..stops {
        let ratio = side[i - 1] / main[i - 1];
        main[i] -= ratio * side[i - 1];
        for k in 0..3 {
            out[i][k] -= ratio * out[i - 1][k];
        }
    }
    for i in (0..stops).rev() {
        for k in 0..3 {
            let next = if i + 1 < stops { out[i + 1][k] } else { 0.0 };
            out[i][k] = (out[i][k] - side[i] * next) / main[i];
        }
    }
    let error = at.iter().zip(samples).map(|(&t, (_, color))| {
        let (i, f) = place(t);
        gap_sq(
            [0, 1, 2].map(|k| out[i][k] * (1.0 - f) + out[i + 1][k] * f),
            *color,
        )
    });
    let error = error.sum();
    (out, error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gradient;
    use crate::palette::Indexed;
    use crate::regions;

    const SIDE: usize = 48;

    /// Divide un'immagine quadrata in fasce orizzontali alte `band` pixel, ognuna
    /// con il colore della sua riga centrale, e prova a fonderle.
    fn bands(band: usize, tints: Tints, color: impl Fn(usize) -> [u8; 4]) -> Fusion {
        let rows = 0..SIDE * SIDE;
        let pixels: Vec<Blend> = rows.clone().map(|i| blend(color(i / SIDE))).collect();
        let mut indexed = Indexed {
            palette: (0..SIDE.div_ceil(band))
                .map(|b| color(b * band + band / 2))
                .collect(),
            pixels: rows.map(|i| (i / SIDE / band) as u16).collect(),
        };
        let regions = regions::segment(&mut indexed, SIDE, SIDE, 0);
        let palette = &indexed.palette;
        let found = gradient::find(&pixels, palette, &regions, tints == Tints::Noisy);
        fuse(&pixels, palette, &regions, &found, tints)
    }

    fn ramp(y: usize) -> [u8; 4] {
        // Cambia pendenza a metà: servono più di due colori.
        let t = y.min(24) * 3 + y.saturating_sub(24);
        [90 + t as u8, 120, 200 - t as u8, 255]
    }

    #[test]
    fn bands_of_a_ramp_become_one() {
        // Anche fasce troppo sottili per avere una sfumatura propria.
        for band in [3, 8, 12] {
            let fusion = bands(band, Tints::Clean, ramp);
            assert!(fusion.roots[1..].iter().all(|&r| r == 1), "{band}");
            let gradient = fusion.gradients[1].as_ref().unwrap();
            assert!((3..=MAX_STOPS).contains(&gradient.colors.len()));
            for y in 0..SIDE {
                let wanted = ramp(y).map(|v| f64::from(v) / 255.0);
                let got = gradient.color([20.0, y as f64 + 0.5]);
                assert!(
                    (0..3).all(|k| (got[k] - wanted[k]).abs() < 4.0 / 255.0),
                    "{y}"
                );
            }
        }
    }

    #[test]
    fn similar_flat_tints_stay_apart() {
        for tints in [Tints::Clean, Tints::Noisy] {
            let fusion = bands(12, tints, |y| [120 + (y / 12 * 8) as u8, 150, 90, 255]);
            assert!((0..).zip(&fusion.roots).all(|(i, &r)| i == r));
        }
    }

    #[test]
    fn a_fusion_makes_no_step_with_its_neighbors() {
        // Tre fasce: unire le prime due sposterebbe il colore accanto alla terza.
        let run = |neighbor: bool| {
            let mut field = Field {
                pixels: &[],
                width: SIDE,
                flat: vec![[0.5; 3]; 4],
                own: &[None, None, None, None],
                inside: vec![vec![0; 50]; 4],
                seams: vec![Seam {
                    between: [2, 3],
                    at: [10.0, 10.0],
                    jump: 0.01,
                    length: 20.0,
                }],
                around: vec![vec![], vec![], vec![0], vec![0]],
                error: vec![0.0; 4],
                tie: TIE,
                roots: (0..4).collect(),
                gradients: vec![None; 4],
            };
            if !neighbor {
                field.roots[3] = 1;
            }
            let moved = Gradient {
                ends: [point(0.0, 0.0), point(0.0, 20.0)],
                colors: vec![[128; 3], [170; 3]],
            };
            field.around(1, 2, &moved)
        };
        assert_eq!(run(true), None);
        // Dentro il gruppo il confine sparisce.
        assert_eq!(run(false), Some(vec![]));
    }

    #[test]
    fn a_clear_step_is_not_a_band() {
        let fusion = bands(12, Tints::Painted, |y| {
            let [r, g, b, a] = ramp(y);
            [r, g + if y < 24 { 0 } else { 60 }, b, a]
        });
        assert_eq!(fusion.roots, [0, 1, 1, 3, 3]);
    }

    #[test]
    fn a_stretch_without_pixels_takes_the_colors_around_it() {
        let at = [0.0, 0.05, 0.1, 0.9, 0.95, 1.0];
        let samples = at.map(|t| ([t, 0.0], [0.5 + 0.2 * t; 3]));
        let (colors, _) = profile(&samples, &at, 8, TIE);
        for (i, c) in colors.iter().enumerate() {
            let expected = 0.5 + 0.2 * i as f64 / 7.0;
            assert!((c[0] - expected).abs() < 0.03, "{i}: {c:?}");
        }
    }
}
