//! Sfumature lineari dentro le regioni.
//!
//! La divisione in regioni spezza una sfumatura in fasce. Qui ogni regione
//! riceve, se serve, una sfumatura a due colori ricavata dai suoi pixel: le
//! fasce restano, ma i loro colori si raccordano. I contorni non cambiano.

use crate::fit::{Point, point};
use crate::mixture::{Blend, blend, distance, unblend};
use crate::regions::Regions;

/// Pixel interni minimi: con meno, una sfumatura non si distingue dalla grana.
const MIN_PIXELS: f64 = 24.0;
/// Quota minima della variazione di colore che la sfumatura deve spiegare.
const MIN_SHARE: f64 = 0.25;
/// Lo stesso per la grafica piatta con artefatti JPEG, dove le sfumature vere
/// sono regolari.
const MIN_FLAT_SHARE: f64 = 0.6;
/// Passaggio di colore minimo da un estremo all'altro, come distanza RGB: sotto,
/// un colore piatto non si distingue.
const MIN_PASSAGE: f64 = 7.0 / 255.0;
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

/// Sfumatura tra colori opachi equidistanti, costante oltre gli estremi.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub ends: [Point; 2],
    pub colors: Vec<[u8; 3]>,
}

impl Gradient {
    /// Colore in un punto, tra 0 e 1.
    pub fn color(&self, [x, y]: [f64; 2]) -> [f64; 3] {
        let [from, to] = self.ends;
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let t = ((x - from.x) * dx + (y - from.y) * dy) / (dx * dx + dy * dy);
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
        let variance = self.square / n - dot(color, color);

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

/// Sfumatura di ogni regione opaca che ne ha bisogno. `ringing` indica grafica
/// piatta con artefatti JPEG.
pub fn find(pixels: &[Blend], palette: &[[u8; 4]], regions: &Regions, ringing: bool) -> Found {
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
            ends,
            colors: colors.to_vec(),
        })
    };
    let gradients: Vec<_> = slopes.into_iter().zip(ranges).map(gradient).collect();
    let wide = sums.iter().map(Sums::wide);
    let even = wide
        .zip(&gradients)
        .map(|(wide, gradient)| wide && gradient.is_none())
        .collect();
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
        find(&pixels, &[[0, 0, 0, 255]], &regions, false)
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
            for (end, got) in found.ends.iter().zip(&found.colors) {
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
}
