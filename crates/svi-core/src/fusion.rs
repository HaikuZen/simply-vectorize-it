//! Fusione delle fasce di una stessa sfumatura.
//!
//! La divisione in regioni spezza un passaggio graduale in fasce. Due regioni
//! vicine diventano una sola se un'unica sfumatura, con più colori lungo una
//! direzione, le descrive quasi bene quanto le due separate.

use std::collections::BTreeMap;

use crate::fit::point;
use crate::gradient::{
    Course, Found, Gradient, MAX_SAMPLES, RIM, SHARP, Sample, Sums, Tints, gap, gap_sq, radial,
    stops,
};
use crate::mixture::{Blend, blend, distance};
use crate::regions::Regions;

/// Salto medio lungo il confine, come distanza RGB, oltre il quale due regioni
/// non sono fasce della stessa sfumatura.
const MAX_JUMP: f64 = 25.0 / 255.0;
/// Lo stesso per le immagini dipinte, dove un colore che cambia in fretta dà fasce
/// ben distinte.
const MAX_PAINTED_JUMP: f64 = 60.0 / 255.0;
/// Quota dei pixel lontani dai bordi netti che serve per unire queste fasce.
const MIN_SEEN: f64 = 0.05;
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
const PAINTED_GRAIN: f64 = 2.0;
/// Una coppia con meno pixel non basta a stimare una sfumatura.
const MIN_PIXELS: usize = 30;

/// Riduzione dell'errore che giustifica una sfumatura radiale.
const BETTER: f64 = 0.7;

/// Regioni da disegnare come una sola.
pub struct Fusion {
    /// Per ogni regione, quella che dà il nome al suo gruppo: se stessa se è sola.
    pub roots: Vec<u32>,
    /// Sfumatura comune di ogni gruppo con più regioni, alla sua radice.
    pub gradients: Vec<Option<Gradient>>,
}

impl Fusion {
    /// Ogni regione per conto suo.
    pub fn none(regions: usize) -> Self {
        Self {
            roots: (0..regions as u32).collect(),
            gradients: vec![None; regions],
        }
    }
}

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
    /// [`GRAIN`] o [`PAINTED_GRAIN`].
    grain: f64,
    /// Vedi [`Tints::tie`].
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
    /// Coppie di gruppi rimaste separate solo per via dei vicini.
    refused: BTreeMap<[usize; 2], Refused>,
}

/// Sfumature che descrivono bene due gruppi, finché hanno questi pixel.
struct Refused {
    pixels: [usize; 2],
    gradients: Vec<Gradient>,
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
    let (limit, grain) = match tints {
        Tints::Painted => (MAX_PAINTED_JUMP, PAINTED_GRAIN),
        Tints::Clean => (MAX_JUMP, GRAIN),
        Tints::Noisy => (MAX_NOISY_JUMP, GRAIN),
    };
    let mut field = Field {
        grain,
        tie: tints.tie(),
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
        refused: BTreeMap::new(),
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
    let solid = |r: u32| flat(r)[3] >= 1.0;
    let varied = |r: u32| found.gradients[r as usize].is_some();
    let even = |r: u32| found.even[r as usize];
    // Solo i pixel lontani dai bordi netti rivelano se la fusione è sbagliata.
    let seen = |r: u32| {
        let r = r as usize;
        field.inside[r].len() as f64 > MIN_SEEN * f64::from(regions.areas[r])
    };
    let mut pairs: Vec<(f64, u32, u32)> = borders
        .into_iter()
        .map(|([a, b], (sum, length))| (sum / length, a, b))
        .filter(|&(jump, a, b)| {
            // Una tinta uniforme si unisce solo a una sfumatura evidente.
            let apart = tints != Tints::Painted && (even(a) && !varied(b) || even(b) && !varied(a));
            let clear = jump < MAX_JUMP || seen(a) && seen(b);
            jump < limit && clear && solid(a) && solid(b) && !apart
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
        // I vicini possono essere cambiati dall'ultima volta, le sfumature no.
        let pixels = [a, b].map(|r| self.inside[r].len());
        let known = self.refused.get(&[a, b]).filter(|r| r.pixels == pixels);
        let suited = if let Some(known) = known {
            let gradients = known.gradients.clone();
            gradients
                .into_iter()
                .find_map(|gradient| self.around(a, b, gradient))
        } else {
            let mut gradients = Vec::new();
            let suited = self.describe(a, b, &mut gradients);
            if suited.is_none() {
                self.refused.insert([a, b], Refused { pixels, gradients });
            }
            suited
        };
        let Some((gradient, around)) = suited else {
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

    /// Cerca una sfumatura comune, prima lineare e poi radiale. In `refused`
    /// restano quelle che i vicini non permettono.
    fn describe(
        &mut self,
        a: usize,
        b: usize,
        refused: &mut Vec<Gradient>,
    ) -> Option<(Gradient, Vec<u32>)> {
        let total = self.inside[a].len() + self.inside[b].len();
        let samples: Vec<Sample> = self.inside[a]
            .iter()
            .chain(&self.inside[b])
            .step_by(total.div_ceil(MAX_SAMPLES))
            .map(|&i| self.sample(i as usize))
            .collect();
        let tie = self.tie;
        let mut suits = |gradient: Gradient| {
            if ![a, b].iter().all(|&r| self.fits(r, &gradient)) {
                return None;
            }
            refused.push(gradient.clone());
            self.around(a, b, gradient)
        };
        let (gradient, error) = linear(&samples, tie)?;
        suits(gradient).or_else(|| {
            let (gradient, found) = radial(&samples)?;
            (found < error * BETTER).then(|| suits(gradient))?
        })
    }

    /// La sfumatura con i tratti di confine dei due gruppi uniti, se nessuno
    /// diventa un gradino.
    fn around(&mut self, a: usize, b: usize, gradient: Gradient) -> Option<(Gradient, Vec<u32>)> {
        let (a, b) = (a as u32, b as u32);
        let mut around = Vec::new();
        let pixels = self.inside[a as usize].len() + self.inside[b as usize].len();
        let grain = ((self.error[a as usize] + self.error[b as usize]) / pixels as f64).sqrt();
        let step = MAX_STEP.max(grain * self.grain);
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
        Some((gradient, around))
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

/// Sfumatura lineare ai minimi quadrati, con il suo errore.
fn linear(samples: &[Sample], tie: f64) -> Option<(Gradient, f64)> {
    let mut sums = Sums::default();
    for &(at, color) in samples {
        sums.add(at, color);
    }
    let slope = sums.slope(0.0)?;
    let along: Vec<f64> = samples.iter().map(|(at, _)| slope.along(*at)).collect();
    let low = along.iter().copied().fold(f64::INFINITY, f64::min) - RIM;
    let high = along.iter().copied().fold(f64::NEG_INFINITY, f64::max) + RIM;
    let at: Vec<f64> = along.iter().map(|t| (t - low) / (high - low)).collect();
    let (colors, error) = stops(samples, &at, tie);
    let ends = [low, high].map(|t| {
        let [x, y] = slope.at(t);
        point(x, y)
    });
    let course = Course::Linear(ends);
    Some((Gradient { course, colors }, error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gradient::{self, MAX_STOPS, TIE, profile};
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
        let found = gradient::find(&pixels, palette, &regions, tints);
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
                grain: GRAIN,
                roots: (0..4).collect(),
                gradients: vec![None; 4],
                refused: BTreeMap::new(),
            };
            if !neighbor {
                field.roots[3] = 1;
            }
            let moved = Gradient {
                course: Course::Linear([point(0.0, 0.0), point(0.0, 20.0)]),
                colors: vec![[128; 3], [170; 3]],
            };
            field.around(1, 2, moved).map(|(_, around)| around)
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
    fn steep_bands_join_only_in_paintings() {
        // Fasce sottili, senza una sfumatura propria, a 26 livelli l'una dall'altra.
        let steep = |y: usize| [5 * y as u8, 5 * y as u8, 240 - 5 * y as u8, 255];
        let joined = |tints| bands(3, tints, steep).roots[1..].iter().all(|&r| r == 1);
        assert!(joined(Tints::Painted));
        assert!(!joined(Tints::Clean));
        assert!(!joined(Tints::Noisy));
    }

    #[test]
    fn thin_lines_stay_in_paintings() {
        // Ogni pixel della riga è su un bordo netto: nessuno la difenderebbe.
        let line = |y: usize| {
            let level = 80 + y as u8 + if y / 2 == 12 { 29 } else { 0 };
            [level, level, level, 255]
        };
        let roots = bands(2, Tints::Painted, line).roots;
        assert_eq!(roots.iter().filter(|&&r| r == roots[13]).count(), 1);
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
