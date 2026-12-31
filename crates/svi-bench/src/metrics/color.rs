//! Differenza di colore CIEDE2000, separata tra bordi e zone piatte.

use super::{EDGE_STEP, mean, percentile};
use crate::raster::Raster;

pub type Lab = [f64; 3];

/// Da sRGB a CIELAB con bianco D65.
pub fn lab(rgb: [u8; 3]) -> Lab {
    let [r, g, b] = rgb.map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let f = |t: f64| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (24389.0 / 27.0 * t + 16.0) / 116.0
        }
    };
    let x = f((0.4124564 * r + 0.3575761 * g + 0.1804375 * b) / 0.95047);
    let y = f(0.2126729 * r + 0.7151522 * g + 0.0721750 * b);
    let z = f((0.0193339 * r + 0.119192 * g + 0.9503041 * b) / 1.08883);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// CIEDE2000 con kL = kC = kH = 1 (Sharma, Wu, Dalal, 2005).
pub fn ciede2000(p: Lab, q: Lab) -> f64 {
    let pow7 = |c: f64| {
        let c7 = c.powi(7);
        (c7 / (c7 + 25f64.powi(7))).sqrt()
    };
    let c_mean = (p[1].hypot(p[2]) + q[1].hypot(q[2])) / 2.0;
    let g = 0.5 * (1.0 - pow7(c_mean));
    let polar = |v: Lab| {
        let a = v[1] * (1.0 + g);
        let hue = if a == 0.0 && v[2] == 0.0 {
            0.0
        } else {
            v[2].atan2(a).to_degrees().rem_euclid(360.0)
        };
        (a.hypot(v[2]), hue)
    };
    let ((c1, h1), (c2, h2)) = (polar(p), polar(q));
    let gray = c1 * c2 == 0.0;
    let mut dh = h2 - h1;
    if gray {
        dh = 0.0;
    } else if dh > 180.0 {
        dh -= 360.0;
    } else if dh < -180.0 {
        dh += 360.0;
    }
    let dl = q[0] - p[0];
    let dc = c2 - c1;
    let dh_big = 2.0 * (c1 * c2).sqrt() * (dh / 2.0).to_radians().sin();
    let l = (p[0] + q[0]) / 2.0;
    let c = (c1 + c2) / 2.0;
    let h = if gray {
        h1 + h2
    } else if (h1 - h2).abs() <= 180.0 {
        (h1 + h2) / 2.0
    } else if h1 + h2 < 360.0 {
        (h1 + h2 + 360.0) / 2.0
    } else {
        (h1 + h2 - 360.0) / 2.0
    };
    let cos = |degrees: f64| degrees.to_radians().cos();
    let t = 1.0 - 0.17 * cos(h - 30.0) + 0.24 * cos(2.0 * h) + 0.32 * cos(3.0 * h + 6.0)
        - 0.20 * cos(4.0 * h - 63.0);
    let l50 = (l - 50.0).powi(2);
    let sl = 1.0 + 0.015 * l50 / (20.0 + l50).sqrt();
    let sc = 1.0 + 0.045 * c;
    let sh = 1.0 + 0.015 * c * t;
    let theta = 30.0 * (-((h - 275.0) / 25.0).powi(2)).exp();
    let rt = -(2.0 * theta).to_radians().sin() * 2.0 * pow7(c);
    let (l, c, h) = (dl / sl, dc / sc, dh_big / sh);
    (l * l + c * c + h * h + rt * c * h).sqrt()
}

/// Pixel del riferimento entro un pixel da un salto di colore.
pub fn edge_mask(reference: &Raster) -> Vec<bool> {
    let (w, h) = (reference.width, reference.height);
    let mut mask = vec![false; w * h];
    let mut mark = |x: usize, y: usize| {
        for ny in y.saturating_sub(1)..(y + 2).min(h) {
            for nx in x.saturating_sub(1)..(x + 2).min(w) {
                mask[ny * w + nx] = true;
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if (x + 1 < w && reference.step(i, i + 1) >= EDGE_STEP)
                || (y + 1 < h && reference.step(i, i + w) >= EDGE_STEP)
            {
                mark(x, y);
            }
        }
    }
    mask
}

pub struct ColorError {
    pub mean: f64,
    pub p95: f64,
    pub edge: Option<f64>,
    pub flat: Option<f64>,
}

/// Confronta su sfondo bianco e, se c'è trasparenza, anche su sfondo nero.
pub fn compare(reference: &Raster, result: &Raster, edges: &[bool]) -> ColorError {
    let backgrounds: &[u8] = if reference.is_opaque() && result.is_opaque() {
        &[255]
    } else {
        &[255, 0]
    };
    let (mut all, mut edge, mut flat) = (Vec::new(), Vec::new(), Vec::new());
    for &background in backgrounds {
        let (a, b) = (reference.over(background), result.over(background));
        for ((a, b), &is_edge) in a.iter().zip(&b).zip(edges) {
            let delta = if a == b {
                0.0
            } else {
                ciede2000(lab(*a), lab(*b))
            };
            all.push(delta);
            if is_edge { &mut edge } else { &mut flat }.push(delta);
        }
    }
    ColorError {
        mean: mean(&all).unwrap_or(0.0),
        p95: percentile(&mut all, 0.95).unwrap_or(0.0),
        edge: mean(&edge),
        flat: mean(&flat),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Coppie pubblicate da Sharma et al., comprese quelle con tinte opposte.
    #[test]
    fn ciede2000_matches_published_pairs() {
        let cases = [
            ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
            ([50.0, -1.3802, -84.2814], [50.0, 0.0, -82.7485], 1.0),
            ([50.0, 0.0, 0.0], [50.0, -1.0, 2.0], 2.3669),
            ([50.0, 2.49, -0.001], [50.0, -2.49, 0.0009], 7.1792),
            ([50.0, 2.49, -0.001], [50.0, -2.49, 0.0011], 7.2195),
            ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492),
            ([50.0, 2.5, 0.0], [58.0, 24.0, 15.0], 19.4535),
            (
                [60.2574, -34.0099, 36.2677],
                [60.4626, -34.1751, 39.4387],
                1.2644,
            ),
            (
                [22.7233, 20.0904, -46.694],
                [23.0331, 14.973, -42.5619],
                2.0373,
            ),
            ([2.0776, 0.0795, -1.135], [0.9033, -0.0636, -0.5514], 0.9082),
        ];
        for (p, q, expected) in cases {
            assert!((ciede2000(p, q) - expected).abs() < 1e-4, "{p:?} {q:?}");
            assert!((ciede2000(q, p) - expected).abs() < 1e-4, "{q:?} {p:?}");
        }
    }

    #[test]
    fn lab_endpoints() {
        let white = lab([255; 3]);
        assert!((white[0] - 100.0).abs() < 1e-3 && white[1].abs() < 0.02);
        assert_eq!(lab([0; 3])[0], 0.0);
        assert!((ciede2000(white, lab([0; 3])) - 100.0).abs() < 0.01);
    }

    #[test]
    fn transparency_is_seen_on_black() {
        let white = Raster::from_straight(1, 1, &[255; 4]);
        let clear = Raster::from_straight(1, 1, &[0; 4]);
        assert!(compare(&white, &clear, &[false]).mean > 49.0);
    }
}
