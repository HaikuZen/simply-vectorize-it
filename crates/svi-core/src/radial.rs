//! Ricerca di una sfumatura radiale: centro, e schiacciamento se è ovale.
//!
//! Il colore dipende solo dalla distanza dal centro, misurata da una forma
//! quadratica. Il profilo dei colori si ricava ai minimi quadrati per ogni
//! centro provato, quindi si cercano solo i due o quattro numeri della forma.

use crate::gradient::{RIM, Sample, TIE, dot, gap_sq, profile};

/// Pixel usati per cercare la forma.
const MAX_SEARCH: usize = 200;
/// Colori del profilo durante la ricerca.
const STOPS: usize = 6;
/// Una superficie curva deve ridurre di tanto l'errore del piano, altrimenti non
/// vale la pena di cercare.
const CURVED: f64 = 0.6;
/// Passi di affinamento, e miglioramento sotto cui ci si ferma.
const STEPS: usize = 12;
const SETTLED: f64 = 0.99;
/// Riduzione dell'errore che giustifica un ovale al posto di un cerchio, e suo
/// schiacciamento massimo: assi in rapporto di circa 4.
const OVAL: f64 = 0.75;
const MAX_OVAL: f64 = 0.88;
/// Schiacciamenti da cui partire.
const BENDS: [[f64; 2]; 4] = [[-0.6, 0.0], [0.6, 0.0], [0.0, -0.6], [0.0, 0.6]];
/// Errore quadratico per pixel che rende inutile cercare un ovale: il solo
/// arrotondamento dei colori ne dà un quarto.
const GOOD: f64 = 1.0 / (255.0 * 255.0);
/// Distanza massima del centro dalla zona, in rapporto alla sua ampiezza: oltre,
/// la sfumatura è quasi lineare.
const MAX_AWAY: f64 = 2.0;

/// Distanza dal centro: `(1 + e)·dx² + 2·q·dx·dy + (1 - e)·dy²`, sotto radice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oval {
    pub center: [f64; 2],
    /// `e` e `q`: zero per un cerchio.
    pub bend: [f64; 2],
}

impl Oval {
    pub fn distance(&self, at: [f64; 2]) -> f64 {
        let [dx, dy] = [0, 1].map(|i| at[i] - self.center[i]);
        let [e, q] = self.bend;
        ((1.0 + e) * dx * dx + 2.0 * q * dx * dy + (1.0 - e) * dy * dy)
            .max(0.0)
            .sqrt()
    }

    /// Estremi della distanza tra i campioni, allargati fino al contorno.
    pub fn range(&self, samples: &[Sample]) -> [f64; 2] {
        let (mut low, mut high) = (f64::INFINITY, 0f64);
        for (at, _) in samples {
            let d = self.distance(*at);
            (low, high) = (low.min(d), high.max(d));
        }
        [(low - RIM).max(0.0), high + RIM]
    }

    /// Semiassi dove la distanza vale uno, il maggiore per primo, e angolo del
    /// maggiore in gradi.
    pub fn axes(&self) -> ([f64; 2], f64) {
        let [e, q] = self.bend;
        let h = e.hypot(q);
        let angle = q.atan2(e).to_degrees() / 2.0 + 90.0;
        ([1.0 / (1.0 - h).sqrt(), 1.0 / (1.0 + h).sqrt()], angle)
    }

    /// Derivate della distanza rispetto a centro e schiacciamento.
    fn slopes(&self, at: [f64; 2]) -> [f64; 4] {
        let [dx, dy] = [0, 1].map(|i| at[i] - self.center[i]);
        let [e, q] = self.bend;
        let d = self.distance(at).max(1e-3);
        [
            -((1.0 + e) * dx + q * dy) / d,
            -(q * dx + (1.0 - e) * dy) / d,
            (dx * dx - dy * dy) / (2.0 * d),
            dx * dy / d,
        ]
    }

    fn moved(&self, by: [f64; 4]) -> Self {
        let mut bend = [self.bend[0] + by[2], self.bend[1] + by[3]];
        let size = bend[0].hypot(bend[1]);
        if size > MAX_OVAL {
            bend = bend.map(|v| v * MAX_OVAL / size);
        }
        Self {
            center: [self.center[0] + by[0], self.center[1] + by[1]],
            bend,
        }
    }
}

/// Posizioni lungo la sfumatura, tra 0 e 1.
pub fn places(oval: &Oval, samples: &[Sample]) -> Vec<f64> {
    let [low, high] = oval.range(samples);
    let place = |(at, _): &Sample| (oval.distance(*at) - low) / (high - low);
    samples.iter().map(place).collect()
}

/// Forma che descrive meglio i campioni, o `None` se il colore non curva.
pub fn find(samples: &[Sample]) -> Option<Oval> {
    if samples.is_empty() {
        return None;
    }
    let few: Vec<Sample> = samples
        .iter()
        .step_by(samples.len().div_ceil(MAX_SEARCH))
        .copied()
        .collect();
    let surface = Surface::new(&few)?;
    let error = |oval: &Oval| profile(&few, &places(oval, &few), STOPS, TIE).1;
    let centers = surface.centers();
    // Il punto di partenza migliore tra gli schiacciamenti dati.
    let start = |bends: &[[f64; 2]]| {
        let forms = bends
            .iter()
            .flat_map(|&bend| centers.iter().map(move |&center| Oval { center, bend }));
        forms
            .map(|oval| (error(&oval), oval))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, oval)| oval)
    };
    let (circle, circle_error) = refine(&few, start(&[[0.0; 2]])?, 2);
    let mut best = circle;
    if circle_error > GOOD * few.len() as f64 {
        // Partendo dal solo cerchio ci si può fermare su una forma sbagliata.
        let (oval, error) = [circle, start(&BENDS)?]
            .into_iter()
            .map(|start| refine(&few, start, 4))
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if error < circle_error * OVAL {
            best = oval;
        }
    }
    let away =
        (0..2).all(|i| (best.center[i] - surface.middle[i]).abs() <= surface.size * MAX_AWAY);
    away.then_some(best)
}

/// Sposta i primi `free` numeri della forma finché l'errore scende.
///
/// A ogni passo si tolgono dalle derivate le parti che un profilo diverso
/// spiegherebbe già (proiezione delle variabili, Kaufman 1975).
fn refine(samples: &[Sample], mut oval: Oval, free: usize) -> (Oval, f64) {
    let mut at = places(&oval, samples);
    let (mut colors, mut error) = profile(samples, &at, STOPS, TIE);
    let mut damping = 1e-3;
    for _ in 0..STEPS {
        let [low, high] = oval.range(samples);
        let rate = (STOPS - 1) as f64 / (high - low);
        let pieces: Vec<([f64; 3], [f64; 3], [f64; 4])> = at
            .iter()
            .zip(samples)
            .map(|(t, (p, color))| {
                let t = t * (STOPS - 1) as f64;
                let i = (t as usize).min(STOPS - 2);
                let f = t - i as f64;
                let (a, b) = (colors[i], colors[i + 1]);
                let rest = [0, 1, 2].map(|k| color[k] - a[k] * (1.0 - f) - b[k] * f);
                (
                    rest,
                    [0, 1, 2].map(|k| (b[k] - a[k]) * rate),
                    oval.slopes(*p),
                )
            })
            .collect();
        let columns: Vec<Vec<[f64; 3]>> = (0..free)
            .map(|j| {
                let column: Vec<Sample> = pieces
                    .iter()
                    .zip(samples)
                    .map(|((_, slope, by), (p, _))| (*p, slope.map(|v| v * by[j])))
                    .collect();
                let (known, _) = profile(&column, &at, STOPS, TIE);
                column
                    .iter()
                    .zip(&at)
                    .map(|((_, v), t)| {
                        let t = t * (STOPS - 1) as f64;
                        let i = (t as usize).min(STOPS - 2);
                        let f = t - i as f64;
                        [0, 1, 2].map(|k| v[k] - known[i][k] * (1.0 - f) - known[i + 1][k] * f)
                    })
                    .collect()
            })
            .collect();
        let mut matrix = [[0.0; 5]; 4];
        for i in 0..free {
            for j in 0..free {
                matrix[i][j] = columns[i]
                    .iter()
                    .zip(&columns[j])
                    .map(|(a, b)| dot(*a, *b))
                    .sum();
            }
            matrix[i][4] = columns[i]
                .iter()
                .zip(&pieces)
                .map(|(a, p)| dot(*a, p.0))
                .sum();
        }
        let before = error;
        // Un passo troppo lungo si accorcia.
        for _ in 0..4 {
            let mut damped = matrix;
            (0..free).for_each(|i| damped[i][i] *= 1.0 + damping);
            let Some(step) = solve(&mut damped, free) else {
                return (oval, error);
            };
            let next = oval.moved(step);
            let places = places(&next, samples);
            let found = profile(samples, &places, STOPS, TIE);
            if found.1 < error {
                (oval, at, colors, error) = (next, places, found.0, found.1);
                damping *= 0.1;
                break;
            }
            damping = (damping * 30.0).max(0.1);
        }
        if error >= before * SETTLED {
            break;
        }
    }
    (oval, error)
}

/// Eliminazione di Gauss con scelta del perno; l'ultima colonna è il termine noto.
fn solve<const N: usize, const M: usize>(m: &mut [[f64; M]; N], n: usize) -> Option<[f64; N]> {
    for i in 0..n {
        let pivot = (i..n).max_by(|&a, &b| m[a][i].abs().total_cmp(&m[b][i].abs()))?;
        m.swap(i, pivot);
        if m[i][i].is_nan() || m[i][i].abs() <= 1e-12 {
            return None;
        }
        for j in i + 1..n {
            let ratio = m[j][i] / m[i][i];
            let row = m[i];
            (i..M).for_each(|k| m[j][k] -= ratio * row[k]);
        }
    }
    let mut out = [0.0; N];
    for i in (0..n).rev() {
        let known: f64 = (i + 1..n).map(|k| m[i][k] * out[k]).sum();
        out[i] = (m[i][M - 1] - known) / m[i][i];
    }
    Some(out)
}

/// Superficie di secondo grado che descrive il colore: dice se curva e, più o
/// meno, attorno a quale punto.
struct Surface {
    middle: [f64; 2],
    size: f64,
    /// Coefficienti di `1, x, y, x², xy, y²` nel colore che curva di più, con
    /// coordinate relative a `middle` e `size`.
    terms: [f64; 6],
}

impl Surface {
    fn new(samples: &[Sample]) -> Option<Self> {
        let n = samples.len() as f64;
        let middle = [0, 1].map(|i| samples.iter().map(|(at, _)| at[i]).sum::<f64>() / n);
        let size = samples
            .iter()
            .flat_map(|(at, _)| [0, 1].map(|i| (at[i] - middle[i]).abs()))
            .fold(1.0, f64::max);
        let terms = |at: &[f64; 2]| {
            let [x, y] = [0, 1].map(|i| (at[i] - middle[i]) / size);
            [1.0, x, y, x * x, x * y, y * y]
        };
        let fit = |count: usize| -> Option<([[f64; 6]; 3], f64)> {
            let mut normal = [[0.0; 6]; 6];
            let mut known = [[0.0; 3]; 6];
            for (at, color) in samples {
                let t = terms(at);
                for i in 0..count {
                    (0..count).for_each(|j| normal[i][j] += t[i] * t[j]);
                    (0..3).for_each(|k| known[i][k] += t[i] * color[k]);
                }
            }
            let mut out = [[0.0; 6]; 3];
            for (k, out) in out.iter_mut().enumerate() {
                let mut m = [[0.0; 7]; 6];
                for i in 0..count {
                    m[i][..6].copy_from_slice(&normal[i]);
                    m[i][i] += 1e-9 * n;
                    m[i][6] = known[i][k];
                }
                *out = solve(&mut m, count)?;
            }
            let error = samples.iter().map(|(at, color)| {
                let t = terms(at);
                let value = out.map(|c| (0..count).map(|i| c[i] * t[i]).sum::<f64>());
                gap_sq(value, *color)
            });
            Some((out, error.sum()))
        };
        let (_, flat) = fit(3)?;
        let (curved, error) = fit(6)?;
        if error.is_nan() || error >= flat * CURVED {
            return None;
        }
        let bend = curved.map(|c| c[3] + c[5]);
        let terms = std::array::from_fn(|i| (0..3).map(|k| curved[k][i] * bend[k]).sum());
        Some(Self {
            middle,
            size,
            terms,
        })
    }

    /// Centri da provare: dove la superficie è piana, il centro della zona e
    /// punti lungo la pendenza media.
    fn centers(&self) -> Vec<[f64; 2]> {
        let [_, x, y, xx, xy, yy] = self.terms;
        let mut out = vec![[0.0, 0.0]];
        let det = 4.0 * xx * yy - xy * xy;
        let still = [(xy * y - 2.0 * yy * x) / det, (xy * x - 2.0 * xx * y) / det];
        if still.iter().all(|v| v.abs() <= MAX_AWAY) {
            out.push(still);
        }
        let length = x.hypot(y);
        if length > 0.0 {
            for far in [-1.5, -1.0, -0.5, 0.5, 1.0, 1.5] {
                out.push([x / length * far, y / length * far]);
            }
        }
        out.iter()
            .map(|c| [0, 1].map(|i| self.middle[i] + c[i] * self.size))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Campioni di una sfumatura, arrotondati a 256 livelli.
    fn samples(oval: Oval, inside: impl Fn(f64, f64) -> bool) -> Vec<Sample> {
        let points = (0..60 * 60).map(|i| [f64::from(i % 60) + 0.5, f64::from(i / 60) + 0.5]);
        points
            .filter(|[x, y]| inside(*x, *y))
            .map(|at| {
                let d = oval.distance(at);
                let c = [230.0 - 2.5 * d, 180.0 - 2.0 * d, 90.0 + d];
                (at, c.map(|v| v.round() / 255.0))
            })
            .collect()
    }

    #[test]
    fn circles_and_ovals_are_recovered() {
        let cases = [
            ([30.0, 30.0], [0.0, 0.0]),
            ([18.0, 22.5], [0.0, 0.0]),
            // Il centro può stare fuori.
            ([30.0, 70.0], [0.0, 0.0]),
            ([30.0, 30.0], [-0.6, 0.0]),
            ([24.0, 31.0], [0.3, 0.4]),
        ];
        for (center, bend) in cases {
            let oval = Oval { center, bend };
            let found = find(&samples(oval, |_, _| true)).unwrap();
            for i in 0..2 {
                assert!(
                    (found.center[i] - center[i]).abs() < 0.5,
                    "{oval:?} {found:?}"
                );
                assert!((found.bend[i] - bend[i]).abs() < 0.03, "{oval:?} {found:?}");
            }
        }
    }

    #[test]
    fn a_ring_is_enough() {
        let oval = Oval {
            center: [28.0, 33.0],
            bend: [0.0; 2],
        };
        let ring = samples(oval, |x, y| {
            (12.0..18.0).contains(&(x - 28.0).hypot(y - 33.0))
        });
        let found = find(&ring).unwrap();
        assert!((found.center[0] - 28.0).hypot(found.center[1] - 33.0) < 0.5);
    }

    #[test]
    fn flat_and_linear_colors_do_not_curve() {
        let plain = |color: fn(f64) -> f64| -> Vec<Sample> {
            let points = (0..900).map(|i| [f64::from(i % 30), f64::from(i / 30)]);
            points.map(|p| (p, [color(p[0]); 3])).collect()
        };
        assert_eq!(find(&plain(|_| 0.5)), None);
        assert_eq!(find(&plain(|x| (x * 3.0).round() / 255.0)), None);
    }

    #[test]
    fn axes_describe_the_oval() {
        let oval = Oval {
            center: [0.0; 2],
            bend: [0.3, 0.4],
        };
        let ([long, short], angle) = oval.axes();
        for (size, turn) in [(long, angle), (short, angle + 90.0)] {
            let (sin, cos) = turn.to_radians().sin_cos();
            assert!((oval.distance([cos * size, sin * size]) - 1.0).abs() < 1e-9);
        }
        assert!(long > short);
    }
}
