//! SSIM sulla luminanza (Wang et al., 2004): finestra gaussiana 11×11, σ 1,5.

use crate::raster::Raster;

const RADIUS: usize = 5;

fn kernel() -> [f64; 11] {
    let mut k = std::array::from_fn(|i| {
        let d = i as f64 - RADIUS as f64;
        (-d * d / (2.0 * 1.5 * 1.5)).exp()
    });
    let sum: f64 = k.iter().sum();
    k.iter_mut().for_each(|v| *v /= sum);
    k
}

/// Sfocatura separabile; restituisce solo le finestre interamente contenute.
fn blur(data: &[f64], w: usize, h: usize, k: &[f64; 11]) -> Vec<f64> {
    let nw = w - 2 * RADIUS;
    let rows: Vec<f64> = (0..h)
        .flat_map(|y| {
            data[y * w..(y + 1) * w]
                .windows(11)
                .map(|s| s.iter().zip(k).map(|(a, b)| a * b).sum())
        })
        .collect();
    let mut out = vec![0.0; nw * (h - 2 * RADIUS)];
    for (y, line) in out.chunks_exact_mut(nw).enumerate() {
        for (i, weight) in k.iter().enumerate() {
            let source = &rows[(y + i) * nw..][..nw];
            for (o, s) in line.iter_mut().zip(source) {
                *o += s * weight;
            }
        }
    }
    out
}

fn luma(raster: &Raster, background: u8) -> Vec<f64> {
    raster
        .over(background)
        .iter()
        .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
        .collect()
}

/// SSIM media, su bianco e su nero se c'è trasparenza. `None` sotto 11 pixel.
pub fn ssim(a: &Raster, b: &Raster) -> Option<f64> {
    let (w, h) = (a.width, a.height);
    if w <= 2 * RADIUS || h <= 2 * RADIUS {
        return None;
    }
    let k = kernel();
    let one = |background| {
        let (x, y) = (luma(a, background), luma(b, background));
        let product =
            |p: &[f64], q: &[f64]| -> Vec<f64> { p.iter().zip(q).map(|(p, q)| p * q).collect() };
        let mx = blur(&x, w, h, &k);
        let my = blur(&y, w, h, &k);
        let xx = blur(&product(&x, &x), w, h, &k);
        let yy = blur(&product(&y, &y), w, h, &k);
        let xy = blur(&product(&x, &y), w, h, &k);
        let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
        let sum: f64 = (0..mx.len())
            .map(|i| {
                let (mx, my) = (mx[i], my[i]);
                let (vx, vy, cov) = (xx[i] - mx * mx, yy[i] - my * my, xy[i] - mx * my);
                ((2.0 * mx * my + c1) * (2.0 * cov + c2))
                    / ((mx * mx + my * my + c1) * (vx + vy + c2))
            })
            .sum();
        sum / mx.len() as f64
    };
    if a.is_opaque() && b.is_opaque() {
        Some(one(255))
    } else {
        Some((one(255) + one(0)) / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(f: impl Fn(usize, usize) -> u8) -> Raster {
        let data = (0..32 * 32)
            .flat_map(|i| {
                let v = f(i % 32, i / 32);
                [v, v, v, 255]
            })
            .collect();
        Raster {
            width: 32,
            height: 32,
            data,
        }
    }

    #[test]
    fn known_values() {
        let checker = gray(|x, y| if (x / 4 + y / 4) % 2 == 0 { 220 } else { 30 });
        assert!((ssim(&checker, &checker).unwrap() - 1.0).abs() < 1e-9);
        let inverted = gray(|x, y| if (x / 4 + y / 4) % 2 == 0 { 30 } else { 220 });
        assert!(ssim(&checker, &inverted).unwrap() < 0.0);
        // Due campi uniformi: resta solo il termine di luminanza.
        let (a, b) = (100.0f64, 150.0f64);
        let c1 = 2.55f64.powi(2);
        let expected = (2.0 * a * b + c1) / (a * a + b * b + c1);
        let actual = ssim(&gray(|_, _| 100), &gray(|_, _| 150)).unwrap();
        assert!((actual - expected).abs() < 1e-9);
    }
}
