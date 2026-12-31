//! Distanza tra i contorni visibili di due disegni.
//!
//! I disegni sono rasterizzati senza anti-aliasing a `SCALE` campioni per
//! pixel. Un contorno è un salto di colore tra campioni vicini, quindi contano
//! solo i bordi visibili: le parti nascoste sotto altre forme non pesano.

use super::{EDGE_STEP, mean, percentile};
use crate::raster::Raster;

/// Campioni per pixel, in ciascuna direzione.
pub const SCALE: usize = 8;
/// Oltre questa distanza, in pixel, il contorno è considerato non corrispondente.
pub const MATCH_LIMIT: f64 = 1.0;
/// Frazione del lato maggiore a cui le distanze vengono limitate.
const CAP: f64 = 0.1;

pub struct Contours {
    width: usize,
    height: usize,
    points: Vec<u32>,
    /// Distanza al quadrato, in campioni, dal contorno più vicino.
    distance: Vec<f32>,
}

impl Contours {
    pub fn new(raster: &Raster) -> Self {
        let (w, h) = (raster.width, raster.height);
        let mut points = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if (x + 1 < w && raster.step(i, i + 1) >= EDGE_STEP)
                    || (y + 1 < h && raster.step(i, i + w) >= EDGE_STEP)
                {
                    points.push(i as u32);
                }
            }
        }
        let distance = squared_distance(w, h, &points);
        Self {
            width: w,
            height: h,
            points,
            distance,
        }
    }

    /// Distanze in pixel dai punti di `self` al contorno di `other`.
    fn distances_to(&self, other: &Self) -> Vec<f64> {
        let cap = CAP * self.width.max(self.height) as f64 / SCALE as f64;
        self.points
            .iter()
            .map(|&i| (f64::from(other.distance[i as usize]).sqrt() / SCALE as f64).min(cap))
            .collect()
    }
}

/// Trasformata euclidea esatta (Felzenszwalb e Huttenlocher, 2012): distanza
/// verticale per colonne, poi inviluppo inferiore di parabole per righe.
fn squared_distance(w: usize, h: usize, points: &[u32]) -> Vec<f32> {
    let far = (w + h) as f32;
    let mut grid = vec![far; w * h];
    for &i in points {
        grid[i as usize] = 0.0;
    }
    for y in 1..h {
        let (above, below) = grid.split_at_mut(y * w);
        for (v, up) in below[..w].iter_mut().zip(&above[(y - 1) * w..]) {
            *v = v.min(up + 1.0);
        }
    }
    for y in (0..h.saturating_sub(1)).rev() {
        let (above, below) = grid.split_at_mut((y + 1) * w);
        for (v, down) in above[y * w..].iter_mut().zip(&below[..w]) {
            *v = v.min(down + 1.0);
        }
    }
    let mut f = vec![0.0f64; w];
    let mut site = vec![0usize; w];
    let mut start = vec![0.0f64; w + 1];
    for row in grid.chunks_exact_mut(w) {
        for (f, &v) in f.iter_mut().zip(row.iter()) {
            *f = f64::from(v) * f64::from(v);
        }
        let mut k = 0;
        site[0] = 0;
        start[0] = f64::NEG_INFINITY;
        start[1] = f64::INFINITY;
        for q in 1..w {
            let s = loop {
                let p = site[k];
                let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2 * (q - p)) as f64;
                if s > start[k] {
                    break s;
                }
                k -= 1;
            };
            k += 1;
            site[k] = q;
            start[k] = s;
            start[k + 1] = f64::INFINITY;
        }
        k = 0;
        for (q, v) in row.iter_mut().enumerate() {
            while start[k + 1] < q as f64 {
                k += 1;
            }
            let d = q as f64 - site[k] as f64;
            *v = (d * d + f[site[k]]) as f32;
        }
    }
    grid
}

pub struct Direction {
    pub mean: f64,
    pub p95: f64,
    /// Quota di contorno più lontana di `MATCH_LIMIT`, tra 0 e 1.
    pub unmatched: f64,
}

pub struct ContourError {
    /// Dal riferimento al risultato: rivela i contorni persi o spostati.
    pub missing: Option<Direction>,
    /// Dal risultato al riferimento: rivela i contorni spuri o spostati.
    pub spurious: Option<Direction>,
}

pub fn compare(reference: &Contours, result: &Contours) -> ContourError {
    let direction = |from: &Contours, to: &Contours| {
        let mut d = from.distances_to(to);
        let mean = mean(&d)?;
        let far = d.iter().filter(|&&d| d > MATCH_LIMIT).count();
        Some(Direction {
            mean,
            unmatched: far as f64 / d.len() as f64,
            p95: percentile(&mut d, 0.95)?,
        })
    };
    ContourError {
        missing: direction(reference, result),
        spurious: direction(result, reference),
    }
}

/// Errore medio misurato su un cerchio traslato, accanto al valore atteso.
pub struct Calibration {
    pub shift: f64,
    pub expected: f64,
    pub measured: f64,
}

/// Per una traslazione `s` piccola rispetto al raggio la distanza media attesa
/// è `2s/π`. Lo scarto residuo indica la risoluzione della misura.
pub fn calibrate() -> crate::Result<Vec<Calibration>> {
    const SIDE: usize = 128;
    let circle = |shift: f64| -> crate::Result<Contours> {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{SIDE}" height="{SIDE}"><rect width="{SIDE}" height="{SIDE}" fill="white"/><circle cx="{}" cy="64.3" r="45.2"/></svg>"#,
            63.7 + shift
        );
        let vector = crate::raster::Vector::parse(&svg)?;
        Ok(Contours::new(&vector.render(
            SIDE * SCALE,
            SIDE * SCALE,
            false,
            false,
        )?))
    };
    let reference = circle(0.0)?;
    [0.0, 0.05, 0.1, 0.25, 0.5, 1.0]
        .into_iter()
        .map(|shift| {
            let error = compare(&reference, &circle(shift)?);
            Ok(Calibration {
                shift,
                expected: 2.0 * shift / std::f64::consts::PI,
                measured: error.missing.map_or(f64::NAN, |d| d.mean),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_transform_matches_brute_force() {
        let (w, h) = (23, 17);
        let points = [5u32, 100, 101, 233, 390];
        let fast = squared_distance(w, h, &points);
        for (i, &d) in fast.iter().enumerate() {
            let expected = points
                .iter()
                .map(|&p| {
                    let p = p as usize;
                    (p % w).abs_diff(i % w).pow(2) + (p / w).abs_diff(i / w).pow(2)
                })
                .min()
                .unwrap();
            assert_eq!(d, expected as f32, "campione {i}");
        }
    }

    #[test]
    fn shifted_circle_has_known_distance() {
        for c in calibrate().unwrap() {
            assert!(
                (c.measured - c.expected).abs() < 0.05,
                "{} atteso {} misurato {}",
                c.shift,
                c.expected,
                c.measured
            );
        }
    }

    #[test]
    fn lost_contour_is_reported() {
        let blank = Raster {
            width: 80,
            height: 80,
            data: vec![255; 80 * 80 * 4],
        };
        let mut square = blank.clone();
        for y in 20..60 {
            for x in 20..60 {
                square.data[(y * 80 + x) * 4] = 0;
            }
        }
        let error = compare(&Contours::new(&square), &Contours::new(&blank));
        let missing = error.missing.unwrap();
        // Limite: 10% di un'immagine di 10 pixel.
        assert_eq!((missing.mean, missing.p95), (1.0, 1.0));
        assert!(error.spurious.is_none());
    }
}
