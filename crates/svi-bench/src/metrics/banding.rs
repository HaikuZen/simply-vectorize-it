//! Gradini: salti di colore visibili dove il riferimento cambia gradualmente.

use super::color::{Lab, lab};
use crate::raster::Raster;

/// Pixel da ogni lato su cui si stima la pendenza del riferimento.
const REACH: usize = 4;
/// Salto oltre la pendenza, in CIELAB, da cui un gradino si nota.
const VISIBLE: f64 = 1.0;

/// Quota di coppie di pixel vicini, lontane dai bordi del riferimento, con un
/// gradino visibile nel risultato. `None` se non ci sono coppie da esaminare.
pub fn share(reference: &Raster, result: &Raster, edges: &[bool]) -> Option<f64> {
    let (w, h) = (reference.width, reference.height);
    let convert = |r: &Raster| -> Vec<Lab> { r.over(255).into_iter().map(lab).collect() };
    let (reference, result) = (convert(reference), convert(result));
    let (mut steps, mut total) = (0usize, 0usize);
    for (length, other, next, line) in [(w, h, 1, w), (h, w, w, 1)] {
        for row in 0..other {
            for at in REACH - 1..length.saturating_sub(REACH) {
                let i = row * line + at * next;
                let window = i - (REACH - 1) * next..=i + REACH * next;
                if window.step_by(next).any(|j| edges[j]) {
                    continue;
                }
                total += 1;
                // Differenza tra le medie dei due lati, che distano `REACH`.
                let slope = |k: usize| {
                    let side = |from: usize| -> f64 {
                        (0..REACH).map(|n| reference[from + n * next][k]).sum()
                    };
                    (side(i + next) - side(i - (REACH - 1) * next)) / (REACH * REACH) as f64
                };
                let jump = (0..3)
                    .map(|k| (result[i + next][k] - result[i][k] - slope(k)).powi(2))
                    .sum::<f64>()
                    .sqrt();
                steps += usize::from(jump >= VISIBLE);
            }
        }
    }
    (total > 0).then_some(steps as f64 / total as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(level: impl Fn(usize) -> usize) -> Raster {
        let data: Vec<u8> = (0..64 * 16)
            .flat_map(|i| {
                let v = level(i % 64) as u8;
                [v, v, v, 255]
            })
            .collect();
        Raster::from_straight(64, 16, &data)
    }

    #[test]
    fn only_bands_are_counted() {
        let ramp = picture(|x| 60 + 2 * x);
        let edges = [false; 64 * 16];
        let score = |r: &Raster| share(&ramp, r, &edges).unwrap();
        assert_eq!(score(&ramp), 0.0);
        // Un gradino ogni otto pixel, solo tra pixel affiancati: 7 su 57 per
        // ognuna delle 16 righe, e nessuno sulle 9 × 64 coppie verticali.
        let bands = picture(|x| 60 + 2 * (x / 8 * 8 + 4));
        let expected = (7 * 16) as f64 / (57 * 16 + 9 * 64) as f64;
        assert!((score(&bands) - expected).abs() < 1e-9, "{}", score(&bands));
        assert_eq!(share(&ramp, &bands, &[true; 64 * 16]), None);
    }
}
