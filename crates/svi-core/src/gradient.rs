//! Sfumature dentro le regioni.
//!
//! La divisione in regioni spezza una sfumatura in fasce. Qui ogni regione
//! riceve, se serve, una sfumatura a due colori ricavata dai suoi pixel: le
//! fasce restano, ma i loro colori si raccordano. I contorni non cambiano.

use crate::fit::{Point, point};
use crate::mixture::{Blend, blend, distance, unblend};
use crate::radial::{self, Oval};
use crate::regions::Regions;

/// Pixel interni minimi: con meno, una sfumatura non si distingue dalla grana.
const MIN_PIXELS: f64 = 24.0;
/// Quota minima della variazione di colore che la sfumatura deve spiegare.
const MIN_SHARE: f64 = 0.25;
/// Lo stesso per la grafica piatta con artefatti JPEG, dove le sfumature vere
/// sono regolari, e per quelle radiali di un'immagine dipinta.
const MIN_FLAT_SHARE: f64 = 0.6;
/// Lo stesso per una sfumatura radiale nella grafica piatta: ha più modi di
/// imitare gli artefatti.
const MIN_ROUND_SHARE: f64 = 0.85;
/// Passaggio di colore minimo da un estremo all'altro, come distanza RGB: sotto,
/// un colore piatto non si distingue.
const MIN_PASSAGE: f64 = 7.0 / 255.0;
/// Senza artefatti basta meno per sapere che una regione non è uniforme.
const MIN_CLEAN_PASSAGE: f64 = 1.5 / 255.0;
/// Pixel interni minimi di una sfumatura radiale con artefatti JPEG o trame, che
/// in una regione piccola la imitano.
const MIN_ROUND_PIXELS: f64 = 200.0;
/// Gli artefatti JPEG si accumulano accanto ai bordi netti e, nella grafica
/// piatta, sembrano sfumature: distanza in pixel da cui sono trascurabili, e
/// contrasto da cui un bordo ne produce.
const RINGING: usize = 3;
pub const SHARP: f32 = 0.15;
/// Varianza della posizione dentro un pixel: evita divisioni per zero nelle
/// regioni larghe un pixel.
const WITHIN: f64 = 1.0 / 12.0;
/// Distanza tra il centro dell'ultimo pixel interno e il contorno.
pub const RIM: f64 = 1.5;

/// Una regione più sottile, in varianza, non mostra se il suo colore cambia:
/// corrisponde a tre righe di pixel interni.
const THIN: f64 = 0.6;

/// Pixel esaminati per ricavare una sfumatura.
pub const MAX_SAMPLES: usize = 2000;
/// Colori di una sfumatura, e riduzione dell'errore che ne giustifica uno in più.
pub const MAX_STOPS: usize = 8;
const WORTH: f64 = 0.93;
/// Legame tra i colori vicini di una sfumatura, in pixel. Senza, un
/// tratto senza pixel prende un colore qualsiasi.
pub const TIE: f64 = 0.1;

/// Sfumatura tra colori opachi equidistanti, costante oltre gli estremi.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub course: Course,
    pub colors: Vec<[u8; 3]>,
}

/// Dove stanno il primo e l'ultimo colore.
#[derive(Debug, Clone, PartialEq)]
pub enum Course {
    Linear([Point; 2]),
    /// A queste distanze dal centro.
    Radial(Oval, [f64; 2]),
}

/// Posizione e colore di un pixel.
pub type Sample = ([f64; 2], [f64; 3]);

impl Course {
    /// Posizione di un colore nell'SVG, dove una radiale comincia dal centro.
    pub fn offset(&self, t: f64) -> f64 {
        match self {
            Self::Linear(_) => t,
            Self::Radial(_, [low, high]) => (low + (high - low) * t) / high,
        }
    }
}

impl Gradient {
    /// Colore in un punto, tra 0 e 1.
    pub fn color(&self, at: [f64; 2]) -> [f64; 3] {
        let t = match &self.course {
            Course::Linear([from, to]) => {
                let (dx, dy) = (to.x - from.x, to.y - from.y);
                ((at[0] - from.x) * dx + (at[1] - from.y) * dy) / (dx * dx + dy * dy)
            }
            Course::Radial(oval, [low, high]) => (oval.distance(at) - low) / (high - low),
        };
        let last = self.colors.len() - 1;
        let t = t.clamp(0.0, 1.0) * last as f64;
        let i = (t as usize).min(last - 1);
        let (a, b, f) = (self.colors[i], self.colors[i + 1], t - i as f64);
        [0, 1, 2].map(|k| (f64::from(a[k]) * (1.0 - f) + f64::from(b[k]) * f) / 255.0)
    }
}

/// Risultato di [`find`], per ogni regione.
pub struct Found {
    pub gradients: Vec<Option<Gradient>>,
    /// Regioni abbastanza grandi da vedere che il colore è uniforme.
    pub even: Vec<bool>,
}

impl Found {
    /// Nessuna sfumatura.
    pub fn flat(regions: usize) -> Self {
        Self {
            gradients: vec![None; regions],
            even: vec![true; regions],
        }
    }
}

/// Somme sui pixel interni di una regione.
#[derive(Clone, Copy, Default)]
pub struct Sums {
    count: f64,
    at: [f64; 2],
    color: [f64; 3],
    /// `xx`, `xy`, `yy`.
    spread: [f64; 3],
    /// Prodotti tra posizione e colore.
    cross: [[f64; 3]; 2],
    square: f64,
}

/// Direzione di massima variazione e colore che cresce lungo di essa.
pub struct Slope {
    center: [f64; 2],
    color: [f64; 3],
    axis: [f64; 2],
    rate: [f64; 3],
}

impl Slope {
    /// Posizione di un punto lungo la direzione.
    pub fn along(&self, [x, y]: [f64; 2]) -> f64 {
        (x - self.center[0]) * self.axis[0] + (y - self.center[1]) * self.axis[1]
    }

    pub fn at(&self, t: f64) -> [f64; 2] {
        [0, 1].map(|i| self.center[i] + self.axis[i] * t)
    }
}

impl Sums {
    pub fn add(&mut self, at: [f64; 2], c: [f64; 3]) {
        self.count += 1.0;
        for i in 0..2 {
            self.at[i] += at[i];
            for k in 0..3 {
                self.cross[i][k] += at[i] * c[k];
            }
        }
        for k in 0..3 {
            self.color[k] += c[k];
            self.square += c[k] * c[k];
        }
        self.spread[0] += at[0] * at[0];
        self.spread[1] += at[0] * at[1];
        self.spread[2] += at[1] * at[1];
    }

    /// Dispersione dei pixel: `xx`, `xy`, `yy`.
    fn spread(&self) -> [f64; 3] {
        let n = self.count;
        let [x, y] = self.at.map(|v| v / n);
        let [xx, xy, yy] = self.spread.map(|v| v / n);
        [xx - x * x + WITHIN, xy - x * y, yy - y * y + WITHIN]
    }

    /// Abbastanza pixel, e non solo lungo una linea.
    fn wide(&self) -> bool {
        let [xx, xy, yy] = self.spread();
        let half = (xx + yy) / 2.0;
        let least = half - ((xx - yy) / 2.0).hypot(xy);
        self.count >= MIN_PIXELS && least >= THIN
    }

    fn variance(&self) -> f64 {
        let n = self.count;
        let color = self.color.map(|v| v / n);
        self.square / n - dot(color, color)
    }

    /// Il colore cambia almeno quanto in un passaggio regolare di questa ampiezza.
    fn varies(&self, passage: f64) -> bool {
        self.variance() >= passage * passage / 12.0
    }

    /// Minimi quadrati con una sola direzione per tutti i canali. `None` se un
    /// colore piatto va quasi altrettanto bene.
    pub fn slope(&self, share: f64) -> Option<Slope> {
        let n = self.count;
        if n < MIN_PIXELS {
            return None;
        }
        let center = self.at.map(|v| v / n);
        let color = self.color.map(|v| v / n);
        let [xx, xy, yy] = self.spread();
        let cross = [0, 1].map(|i| [0, 1, 2].map(|k| self.cross[i][k] / n - center[i] * color[k]));
        let variance = self.variance();

        // La riduzione dell'errore lungo `u` è (u·M·u) / (u·S·u), con S la
        // dispersione dei pixel: la migliore è un autovettore di S⁻¹·M.
        let m = [
            dot(cross[0], cross[0]),
            dot(cross[0], cross[1]),
            dot(cross[1], cross[1]),
        ];
        let det = xx * yy - xy * xy;
        let a = (yy * m[0] - xy * m[1]) / det;
        let b = (yy * m[1] - xy * m[2]) / det;
        let c = (xx * m[1] - xy * m[0]) / det;
        let d = (xx * m[2] - xy * m[1]) / det;
        let half = (a + d) / 2.0;
        let gain = half + (half * half - (a * d - b * c)).max(0.0).sqrt();
        // Scritto così, un valore non valido lascia il colore piatto.
        if !(gain > 0.0 && gain >= share * variance) {
            return None;
        }
        let long = |[x, y]: [f64; 2]| x.hypot(y);
        let (p, q) = ([b, gain - a], [gain - d, c]);
        let mut axis = if long(p) >= long(q) { p } else { q };
        let mut length = long(axis);
        if length <= gain * 1e-9 {
            // Ogni direzione va bene.
            (axis, length) = ([1.0, 0.0], 1.0);
        }
        let [u, v] = axis.map(|v| v / length);
        let spread = u * u * xx + 2.0 * u * v * xy + v * v * yy;
        Some(Slope {
            center,
            color,
            axis: [u, v],
            rate: [0, 1, 2].map(|k| (u * cross[0][k] + v * cross[1][k]) / spread),
        })
    }
}

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    gap_sq(a, b).sqrt()
}

pub fn gap_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [0, 1, 2].map(|k| a[k] - b[k]);
    dot(d, d)
}

/// Sfumatura radiale ai minimi quadrati, con il suo errore.
pub fn radial(samples: &[Sample]) -> Option<(Gradient, f64)> {
    let oval = radial::find(samples)?;
    let (colors, error) = stops(samples, &radial::places(&oval, samples), TIE);
    let course = Course::Radial(oval, oval.range(samples));
    Some((Gradient { course, colors }, error))
}

/// Colori che servono, ai minimi quadrati, ed errore che resta.
pub fn stops(samples: &[Sample], at: &[f64], tie: f64) -> (Vec<[u8; 3]>, f64) {
    let cells = cells(samples, at);
    let mut best = (2, Normal::gather(&cells, 2).solve(2, tie));
    for stops in 3..=MAX_STOPS {
        let found = Normal::gather(&cells, stops).solve(stops, tie);
        if found.1 < best.1.1 * WORTH {
            best = (stops, found);
        }
    }
    let (count, (colors, error)) = best;
    let colors = colors[..count].iter().map(|c| {
        let [r, g, b] = c.map(|v| v as f32);
        let [r, g, b, _] = unblend(&[r, g, b, 1.0]);
        [r, g, b]
    });
    (colors.collect(), error)
}

/// Colori equidistanti; quelli oltre il numero richiesto non contano.
pub type Stops = [[f64; 3]; MAX_STOPS];

/// Profilo lineare a tratti con `stops` colori equidistanti, e il suo errore.
pub fn profile(samples: &[Sample], at: &[f64], stops: usize, tie: f64) -> (Stops, f64) {
    let mut normal = Normal::default();
    for (&t, (_, color)) in at.iter().zip(samples) {
        let t = t * (stops - 1) as f64;
        let i = (t as i32 as usize).min(stops - 2).min(MAX_STOPS - 2);
        let f = t - i as i32 as f64;
        let g = 1.0 - f;
        normal.main[i] += g * g;
        normal.main[i + 1] += f * f;
        normal.side[i] += f * g;
        for k in 0..3 {
            normal.known[i][k] += g * color[k];
            normal.known[i + 1][k] += f * color[k];
        }
        normal.squares += dot(*color, *color);
    }
    normal.solve(stops, tie)
}

/// Parti in cui si divide la sfumatura: ogni numero di colori fino a [`MAX_STOPS`]
/// ne comprende un numero intero per tratto.
const CELLS: usize = 420;

/// Somme sui campioni di una parte; `u` è la posizione al suo interno.
#[derive(Clone, Copy, Default)]
struct Cell {
    count: f64,
    u: f64,
    uu: f64,
    color: [f64; 3],
    color_u: [f64; 3],
    squares: f64,
}

/// Legge i campioni una volta sola per tutti i numeri di colori.
fn cells(samples: &[Sample], at: &[f64]) -> Vec<Cell> {
    let mut cells = vec![Cell::default(); CELLS];
    for (&t, (_, color)) in at.iter().zip(samples) {
        let t = t * CELLS as f64;
        let i = (t as usize).min(CELLS - 1);
        let u = t - i as f64;
        let cell = &mut cells[i];
        cell.count += 1.0;
        cell.u += u;
        cell.uu += u * u;
        for (k, c) in color.iter().enumerate() {
            cell.color[k] += c;
            cell.color_u[k] += u * c;
        }
        cell.squares += dot(*color, *color);
    }
    cells
}

/// Equazioni normali del profilo, tridiagonali.
#[derive(Default)]
struct Normal {
    main: [f64; MAX_STOPS],
    side: [f64; MAX_STOPS],
    known: Stops,
    squares: f64,
}

impl Normal {
    fn gather(cells: &[Cell], stops: usize) -> Self {
        let mut normal = Self::default();
        let size = CELLS / (stops - 1);
        let m = size as f64;
        for (i, cells) in cells.chunks_exact(size).enumerate() {
            for (j, cell) in cells.iter().enumerate().filter(|(_, c)| c.count > 0.0) {
                let j = j as f64;
                let f = (j * cell.count + cell.u) / m;
                let ff = (j * j * cell.count + 2.0 * j * cell.u + cell.uu) / (m * m);
                normal.main[i] += cell.count - 2.0 * f + ff;
                normal.main[i + 1] += ff;
                normal.side[i] += f - ff;
                for k in 0..3 {
                    let after = (j * cell.color[k] + cell.color_u[k]) / m;
                    normal.known[i][k] += cell.color[k] - after;
                    normal.known[i + 1][k] += after;
                }
                normal.squares += cell.squares;
            }
        }
        normal
    }

    /// Colori, ed errore ricavato dalle stesse somme senza rileggere i campioni.
    ///
    /// Ogni colore è legato appena a quelli accanto: da solo, in un tratto senza
    /// pixel, diventerebbe nero. Il termine fisso evita divisioni per zero.
    fn solve(&self, stops: usize, tie: f64) -> (Stops, f64) {
        let (mut main, mut out) = (self.main, self.known);
        let side = self.side.map(|v| v - tie);
        for (i, v) in main[..stops].iter_mut().enumerate() {
            *v += 1e-6
                + if i == 0 || i == stops - 1 {
                    tie
                } else {
                    2.0 * tie
                };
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
        let mut error = self.squares;
        for i in 0..stops {
            error += self.main[i] * dot(out[i], out[i]) - 2.0 * dot(out[i], self.known[i]);
            if i + 1 < stops {
                error += 2.0 * self.side[i] * dot(out[i], out[i + 1]);
            }
        }
        (out, error.max(0.0))
    }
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

impl Tints {
    /// Nelle immagini pulite una sfumatura lineare fa a meno di [`TIE`].
    pub fn tie(self) -> f64 {
        if self == Self::Clean { 0.0 } else { TIE }
    }
}

/// Sfumatura di ogni regione opaca che ne ha bisogno.
pub fn find(pixels: &[Blend], palette: &[[u8; 4]], regions: &Regions, tints: Tints) -> Found {
    let ringing = tints == Tints::Noisy;
    let (w, h) = (regions.width, regions.height);
    let labels = &regions.labels;
    // Accanto a un'altra regione il colore può essere una miscela.
    let inner = |i: usize| {
        let (x, y, own) = (i % w, i / w, labels[i]);
        let columns = x.saturating_sub(1)..(x + 2).min(w);
        (y.saturating_sub(1)..(y + 2).min(h))
            .all(|y| columns.clone().all(|x| labels[y * w + x] == own))
    };
    let solid = |r: u32| palette[usize::from(regions.colors[r as usize])][3] == 255;
    let near = if ringing {
        near_edges(palette, regions)
    } else {
        vec![false; labels.len()]
    };
    let inside: Vec<usize> = (0..labels.len())
        .filter(|&i| !near[i] && pixels[i][3] >= 1.0 && solid(labels[i]) && inner(i))
        .collect();
    let at = |i: usize| [(i % w) as f64 + 0.5, (i / w) as f64 + 0.5];

    let mut sums = vec![Sums::default(); regions.colors.len()];
    for &i in &inside {
        sums[labels[i] as usize].add(at(i), [0, 1, 2].map(|k| f64::from(pixels[i][k])));
    }
    let share = if ringing { MIN_FLAT_SHARE } else { MIN_SHARE };
    let slopes: Vec<Option<Slope>> = sums.iter().map(|s| s.slope(share)).collect();
    let mut ranges = vec![(f64::INFINITY, f64::NEG_INFINITY); slopes.len()];
    for &i in &inside {
        let region = labels[i] as usize;
        if let Some(s) = &slopes[region] {
            let t = s.along(at(i));
            let range = &mut ranges[region];
            *range = (range.0.min(t), range.1.max(t));
        }
    }
    let gradient = |(slope, range): (Option<Slope>, (f64, f64))| {
        let s = slope?;
        let ends = [range.0 - RIM, range.1 + RIM];
        if dot(s.rate, s.rate).sqrt() * (ends[1] - ends[0]) < MIN_PASSAGE {
            return None;
        }
        let colors = ends.map(|t| {
            let c = [0, 1, 2].map(|k| (s.color[k] + s.rate[k] * t) as f32);
            let [r, g, b, _] = unblend(&[c[0], c[1], c[2], 1.0]);
            [r, g, b]
        });
        let ends = ends.map(|t| {
            let [x, y] = s.at(t);
            point(x, y)
        });
        (colors[0] != colors[1]).then(|| Gradient {
            course: Course::Linear(ends),
            colors: colors.to_vec(),
        })
    };
    let mut gradients: Vec<_> = slopes.into_iter().zip(ranges).map(gradient).collect();
    let mut even: Vec<bool> = (sums.iter().zip(&gradients))
        .map(|(sums, gradient)| sums.wide() && gradient.is_none())
        .collect();
    // Un anello di una sfumatura radiale non ha una direzione, ma non è uniforme.
    let (least, count) = if tints == Tints::Clean {
        (MIN_CLEAN_PASSAGE, MIN_PIXELS)
    } else {
        (MIN_PASSAGE, MIN_ROUND_PIXELS)
    };
    let mut samples: Vec<Vec<Sample>> = vec![Vec::new(); gradients.len()];
    let ring: Vec<bool> = (sums.iter().zip(&even))
        .map(|(sums, &even)| even && sums.count >= count && sums.varies(least))
        .collect();
    for &i in &inside {
        let region = labels[i] as usize;
        if ring[region] {
            samples[region].push((at(i), [0, 1, 2].map(|k| f64::from(pixels[i][k]))));
        }
    }
    for (region, samples) in samples.into_iter().enumerate() {
        let step = samples.len().div_ceil(MAX_SAMPLES).max(1);
        let samples: Vec<Sample> = samples.into_iter().step_by(step).collect();
        let sums = &sums[region];
        let Some((gradient, error)) = radial(&samples) else {
            continue;
        };
        let share = match tints {
            Tints::Painted => MIN_FLAT_SHARE,
            Tints::Clean => share,
            Tints::Noisy => MIN_ROUND_SHARE,
        };
        if error <= (1.0 - share) * sums.variance() * samples.len() as f64 {
            even[region] = false;
            gradients[region] = sums.varies(MIN_PASSAGE).then_some(gradient);
        }
    }
    Found { gradients, even }
}

/// Pixel a meno di `RINGING` da un bordo netto.
fn near_edges(palette: &[[u8; 4]], regions: &Regions) -> Vec<bool> {
    let (w, h) = (regions.width, regions.height);
    let colors: Vec<Blend> = palette.iter().map(|&c| blend(c)).collect();
    let color = |i: usize| regions.colors[regions.labels[i] as usize];
    let sharp = |i: usize, j: usize| {
        let (a, b) = (color(i), color(j));
        a != b && distance(&colors[usize::from(a)], &colors[usize::from(b)]) > SHARP
    };
    let mut out = vec![false; w * h];
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        if (x + 1 < w && sharp(i, i + 1)) || (y + 1 < h && sharp(i, i + w)) {
            for y in y.saturating_sub(RINGING - 1)..(y + 1 + RINGING).min(h) {
                out[y * w..][x.saturating_sub(RINGING - 1)..(x + 1 + RINGING).min(w)].fill(true);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixture::blend;

    const SIDE: usize = 40;

    /// Sfumatura dell'unica regione di un'immagine quadrata.
    fn whole(color: impl Fn(f64, f64) -> [f64; 3]) -> Option<Gradient> {
        let pixels: Vec<Blend> = (0..SIDE * SIDE)
            .map(|i| {
                let c = color((i % SIDE) as f64 + 0.5, (i / SIDE) as f64 + 0.5);
                let [r, g, b] = c.map(|v| v.round() as u8);
                blend([r, g, b, 255])
            })
            .collect();
        let regions = Regions {
            width: SIDE,
            height: SIDE,
            labels: vec![1; SIDE * SIDE],
            colors: vec![0, 0],
            areas: vec![0, (SIDE * SIDE) as u32],
            saddles: Vec::new(),
        };
        find(&pixels, &[[0, 0, 0, 255]], &regions, Tints::Clean)
            .gradients
            .swap_remove(1)
    }

    #[test]
    fn a_ramp_is_recovered() {
        for turn in 0..12 {
            let (sin, cos) = (f64::from(turn) * 0.5).sin_cos();
            let along = |x: f64, y: f64| (x - 20.0) * cos + (y - 20.0) * sin;
            let color = |t: f64| [120.0 + 2.0 * t, 130.0 - t, 90.0];
            let found = whole(|x, y| color(along(x, y))).unwrap();
            let Course::Linear(ends) = &found.course else {
                panic!("{found:?}");
            };
            for (end, got) in ends.iter().zip(&found.colors) {
                for (a, b) in color(along(end.x, end.y)).into_iter().zip(*got) {
                    assert!((a - f64::from(b)).abs() < 1.1, "{turn}: {found:?}");
                }
            }
        }
    }

    #[test]
    fn flat_or_grainy_colors_stay_flat() {
        assert_eq!(whole(|_, _| [200.0, 30.0, 40.0]), None);
        let grain = |x: f64, y: f64| ((x * 7.0 + y * 13.0) as u32 % 9) as f64;
        assert_eq!(whole(|x, y| [120.0 + grain(x, y); 3]), None);
        // Un passaggio di due livelli non si vede.
        assert_eq!(whole(|x, _| [120.0 + x / 20.0; 3]), None);
    }

    #[test]
    fn sums_give_the_same_profile_as_samples() {
        let samples: Vec<Sample> = (0..900)
            .map(|i| {
                let t = f64::from(i) / 900.0;
                let noise = f64::from(i * 7919 % 101) / 5000.0;
                (
                    [t, 0.0],
                    [t * t + noise, 0.4 - noise, (5.0 * t).sin() / 2.0],
                )
            })
            .collect();
        let at: Vec<f64> = samples.iter().map(|(at, _)| at[0]).collect();
        let cells = cells(&samples, &at);
        for stops in 2..=MAX_STOPS {
            let (colors, error) = profile(&samples, &at, stops, TIE);
            let (same, same_error) = Normal::gather(&cells, stops).solve(stops, TIE);
            let direct = at.iter().zip(&samples).map(|(t, (_, color))| {
                let t = t * (stops - 1) as f64;
                let i = (t as usize).min(stops - 2);
                let f = t - i as f64;
                let value = [0, 1, 2].map(|k| colors[i][k] * (1.0 - f) + colors[i + 1][k] * f);
                gap_sq(value, *color)
            });
            let direct: f64 = direct.sum();
            assert!((error - direct).abs() < 1e-9 && (same_error - direct).abs() < 1e-9);
            let gaps = colors.iter().zip(&same).map(|(a, b)| gap_sq(*a, *b));
            assert!(gaps.sum::<f64>() < 1e-18);
        }
    }
}
