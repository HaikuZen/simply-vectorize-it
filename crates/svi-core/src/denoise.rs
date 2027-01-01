//! Stima e riduzione degli artefatti JPEG.
//!
//! La compressione lascia oscillazioni accanto ai bordi, nel raggio di un
//! blocco da 8 pixel, mentre lontano dai bordi le zone piatte restano piatte.

use std::ops::Range;

use crate::mixture::{Blend, coverage, distance};

/// Luminosità e crominanza, con la trasparenza a parte.
fn luma(c: &Blend) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// Escursione locale oltre la quale c'è un bordo.
const EDGE: f32 = 0.03;
/// Escursione locale sotto la quale la zona dovrebbe essere piatta.
const QUIET: f32 = 0.1;
/// Distanza dai bordi entro cui si cercano le oscillazioni.
const ZONE: usize = 5;

/// Ampiezza tipica delle oscillazioni, tra 0 e 1. Nelle immagini mai compresse
/// è zero, perché la maggior parte dei pixel accanto ai bordi è piatta.
pub fn estimate(pixels: &[Blend], w: usize, h: usize) -> f32 {
    if w < 3 || h < 3 {
        return 0.0;
    }
    let y: Vec<f32> = pixels.iter().map(luma).collect();
    let mut quiet = vec![f32::NAN; y.len()];
    let mut zone = vec![false; y.len()];
    for cy in 1..h - 1 {
        for cx in 1..w - 1 {
            let i = cy * w + cx;
            let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
            for row in [i - w, i, i + w] {
                for &v in &y[row - 1..=row + 1] {
                    low = low.min(v);
                    high = high.max(v);
                }
            }
            if high - low < QUIET {
                quiet[i] = (y[i] - (y[i - 1] + y[i + 1] + y[i - w] + y[i + w]) / 4.0).abs();
            } else if high - low > EDGE {
                for v in cy.saturating_sub(ZONE)..(cy + ZONE + 1).min(h) {
                    let row = v * w;
                    zone[row + cx.saturating_sub(ZONE)..row + (cx + ZONE + 1).min(w)].fill(true);
                }
            }
        }
    }
    let mut found: Vec<f32> = quiet
        .into_iter()
        .zip(zone)
        .filter(|(d, near)| *near && !d.is_nan())
        .map(|(d, _)| d)
        .collect();
    if found.is_empty() {
        return 0.0;
    }
    let middle = found.len() / 2;
    if *found.select_nth_unstable_by(middle, f32::total_cmp).1 == 0.0 {
        return 0.0;
    }
    let sum: f64 = found.iter().map(|d| f64::from(d * d)).sum();
    (sum / found.len() as f64).sqrt() as f32
}

/// Raggio e ripetizioni della media tra pixel simili.
const REACH: usize = 3;
const PASSES: usize = 3;
/// Differenza di colore, in multipli del rumore, oltre la quale due pixel non
/// si mescolano e tra loro può esserci un bordo.
const RANGE: f32 = 5.0;
const MIN_RANGE: f32 = 0.01;
/// Contrasto minimo di un bordo.
const CONTRAST: f32 = 0.06;
/// Un pixel così vicino al colore di un vicino è già arrivato.
const STILL: f32 = 0.02;
/// Distanza massima dal segmento tra i due colori. È ampia perché la crominanza
/// a metà risoluzione sfuma più della luminosità.
const RESIDUAL: f32 = 0.2;

/// Media tra pixel vicini e simili: spegne le oscillazioni e conserva i bordi,
/// molto più ampi di `noise`.
pub fn smooth(mut pixels: Vec<Blend>, w: usize, h: usize, noise: f32) -> Vec<Blend> {
    for pixel in &mut pixels {
        *pixel = split(pixel);
    }
    let range = (noise * RANGE).max(MIN_RANGE);
    let scale = 1.0 / (range * range);
    // Dove tutto è opaco la trasparenza non cambia nulla.
    let mut pixels = if pixels.iter().all(|p| p[3] == 1.0) {
        smooth_channels::<3>(pixels, w, h, scale)
    } else {
        smooth_channels::<4>(pixels, w, h, scale)
    };
    for pixel in &mut pixels {
        *pixel = join(pixel);
    }
    pixels
}

/// Usa solo i primi `K` canali; gli altri devono essere uguali ovunque.
fn smooth_channels<const K: usize>(
    mut pixels: Vec<Blend>,
    w: usize,
    h: usize,
    scale: f32,
) -> Vec<Blend> {
    // Un canale alla volta: pixel vicini stanno nello stesso registro.
    let mut from: [Vec<f32>; K] = std::array::from_fn(|k| pixels.iter().map(|p| p[k]).collect());
    let mut to = from.clone();
    for _ in 0..PASSES {
        for y in 0..h {
            let rows = y.saturating_sub(REACH)..(y + REACH + 1).min(h);
            // Lontano dai lati, più pixel insieme: hanno gli stessi vicini.
            let inner = w.saturating_sub(2 * REACH) / LANES * LANES;
            for x in (REACH..REACH + inner).step_by(LANES) {
                let near = |v: usize| v * w + x - REACH..v * w + x + REACH + 1;
                let colors = average::<LANES, K>(&from, y * w + x, rows.clone().map(near), scale);
                for (to, colors) in to.iter_mut().zip(colors) {
                    to[y * w + x..][..LANES].copy_from_slice(&colors);
                }
            }
            for x in (0..w.min(REACH)).chain(REACH + inner..w) {
                let columns = x.saturating_sub(REACH)..(x + REACH + 1).min(w);
                let near = |v: usize| v * w + columns.start..v * w + columns.end;
                let colors = average::<1, K>(&from, y * w + x, rows.clone().map(near), scale);
                for (to, [color]) in to.iter_mut().zip(colors) {
                    to[y * w + x] = color;
                }
            }
        }
        std::mem::swap(&mut from, &mut to);
    }
    for (k, channel) in from.iter().enumerate() {
        for (pixel, value) in pixels.iter_mut().zip(channel) {
            pixel[k] = *value;
        }
    }
    pixels
}

/// Pixel elaborati insieme, quanti ne contiene un registro vettoriale.
const LANES: usize = 4;

/// Media pesata attorno a `N` pixel consecutivi da `center`. `near` elenca i
/// vicini del primo, una riga alla volta.
fn average<const N: usize, const K: usize>(
    from: &[Vec<f32>; K],
    center: usize,
    near: impl Iterator<Item = Range<usize>>,
    scale: f32,
) -> [[f32; N]; K] {
    let load = |at: usize| -> [[f32; N]; K] {
        from.each_ref()
            .map(|c| *c[at..].first_chunk().unwrap_or(&[0.0; N]))
    };
    let own = load(center);
    let (mut sum, mut total) = ([[0.0f32; N]; K], [0.0f32; N]);
    for at in near.flatten() {
        let other = load(at);
        let mut d = [0.0f32; N];
        for k in 0..K {
            for n in 0..N {
                let gap = other[k][n] - own[k][n];
                d[n] += gap * gap;
            }
        }
        // Peso che si annulla a distanza finita: un colore davvero diverso non
        // conta affatto.
        let weight: [f32; N] = std::array::from_fn(|n| {
            let w = 1.0 - d[n] * scale;
            let w = if w > 0.0 { w } else { 0.0 };
            w * w
        });
        for k in 0..K {
            for n in 0..N {
                sum[k][n] += other[k][n] * weight[n];
            }
        }
        for n in 0..N {
            total[n] += weight[n];
        }
    }
    sum.map(|sum| std::array::from_fn(|n| sum[n] / total[n]))
}

/// La crominanza conta meno: il JPEG la conserva a metà risoluzione.
const CHROMA: f32 = 0.4;

/// Luminosità e crominanza, ognuna con il proprio peso nelle distanze.
pub fn weigh(c: &Blend, light: f32, tint: f32) -> Blend {
    let y = luma(c);
    [y * light, (c[2] - y) * tint, (c[0] - y) * tint, c[3]]
}

pub fn split(c: &Blend) -> Blend {
    weigh(c, 1.0, CHROMA)
}

pub fn join([y, b, r, a]: &Blend) -> Blend {
    let (b, r) = (b / CHROMA + y, r / CHROMA + y);
    [r, (y - 0.299 * r - 0.114 * b) / 0.587, b, *a]
}

/// Pesi per attribuire i pixel dei bordi: tra due grigi la distanza resta quella
/// tra i colori, mentre la tinta, che sfuma più in là, conta la metà.
const CLIMB_LIGHT: f32 = 1.732;
const CLIMB_TINT: f32 = 0.866;

/// Attribuisce ogni pixel intermedio al colore verso cui tende: finché sta su
/// un pendio tra due vicini opposti, passa a quello più simile. Restano fermi
/// zone piatte, creste e valli, cioè i tratti sottili.
pub fn climb(pixels: &[Blend], w: usize, h: usize, noise: f32) -> Vec<u32> {
    let contrast = (noise * RANGE).max(CONTRAST);
    let pixels: Vec<Blend> = pixels
        .iter()
        .map(|c| weigh(c, CLIMB_LIGHT, CLIMB_TINT))
        .collect();
    let next: Vec<u32> = (0..pixels.len())
        .map(|i| {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            let mut best = (contrast, i);
            for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                let at = |k: isize| {
                    let (x, y) = (x + k * dx, y + k * dy);
                    (x >= 0 && y >= 0 && x < w as isize && y < h as isize)
                        .then(|| (y * w as isize + x) as usize)
                };
                let (Some(a), Some(b)) = (at(1), at(-1)) else {
                    continue;
                };
                let (ca, cb) = (&pixels[a], &pixels[b]);
                let far = distance(ca, cb);
                if far <= best.0 {
                    continue;
                }
                let (t, gap) = coverage(&pixels[i], ca, cb);
                if gap > RESIDUAL || !(0.0..=1.0).contains(&t) {
                    continue;
                }
                let target = if t >= 0.5 { a } else { b };
                if far * t.min(1.0 - t) > STILL {
                    best = (far, target);
                }
            }
            best.1 as u32
        })
        .collect();
    (0..pixels.len() as u32)
        .map(|mut i| {
            for _ in 0..STEPS {
                i = next[i as usize];
            }
            i
        })
        .collect()
}

/// Larghezza massima di un bordo sfumato, per lato.
const STEPS: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;

    /// Un bordo verticale sfumato, con eventuali oscillazioni ai lati.
    fn edge(wave: f32) -> Vec<Blend> {
        (0..32 * 32)
            .map(|i| {
                let (x, y) = (i % 32, i / 32);
                let level = match x {
                    0..15 => 1.0,
                    15 => 0.4,
                    _ => 0.0,
                };
                let sign = if (x + y) % 2 == 0 { wave } else { -wave };
                let v = level + if x == 15 { 0.0 } else { sign };
                [v, v, v, 1.0]
            })
            .collect()
    }

    #[test]
    fn clean_images_have_no_noise() {
        assert_eq!(estimate(&edge(0.0), 32, 32), 0.0);
        assert_eq!(estimate(&[[0.5; 4]; 4], 2, 2), 0.0);
        assert!(estimate(&edge(0.02), 32, 32) > 0.02);
    }

    /// La stessa media, un pixel alla volta.
    fn plain(from: &[Blend], w: usize, h: usize, scale: f32) -> Vec<Blend> {
        (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let (mut sum, mut total) = ([0.0f32; 4], 0.0f32);
                for v in y.saturating_sub(REACH)..(y + REACH + 1).min(h) {
                    for u in x.saturating_sub(REACH)..(x + REACH + 1).min(w) {
                        let p = &from[v * w + u];
                        let d: f32 = (0..4).map(|k| (p[k] - from[i][k]).powi(2)).sum();
                        let weight = (1.0 - d * scale).max(0.0).powi(2);
                        (0..4).for_each(|k| sum[k] += p[k] * weight);
                        total += weight;
                    }
                }
                sum.map(|s| s / total)
            })
            .collect()
    }

    #[test]
    fn blocks_of_pixels_give_the_same_average() {
        for w in [1, 5, 6, 9, 10, 23] {
            let wave = |i: usize, k: usize| ((i * 7 + k * 5) % 11) as f32 / 40.0;
            let pixels: Vec<Blend> = (0..w * 9)
                .map(|i| [wave(i, 0), wave(i, 1), wave(i, 2), 1.0 - wave(i, 3)])
                .collect();
            let opaque: Vec<Blend> = pixels.iter().map(|p| [p[0], p[1], p[2], 1.0]).collect();
            let expected = |mut pixels: Vec<Blend>| {
                for _ in 0..PASSES {
                    pixels = plain(&pixels, w, 9, 20.0);
                }
                pixels
            };
            let found = smooth_channels::<4>(pixels.clone(), w, 9, 20.0);
            assert_eq!(found, expected(pixels), "{w}");
            let found = smooth_channels::<3>(opaque.clone(), w, 9, 20.0);
            assert_eq!(found, expected(opaque), "{w}");
        }
    }

    #[test]
    fn smoothing_keeps_edges() {
        let smoothed = smooth(edge(0.02), 32, 32, 0.03);
        for (i, p) in smoothed.iter().enumerate() {
            let expected = match i % 32 {
                0..15 => 1.0,
                15 => 0.4,
                _ => 0.0,
            };
            assert!((p[0] - expected).abs() < 0.01, "{i}: {p:?}");
        }
        // Il pixel intermedio va dalla parte del colore più vicino.
        let source = climb(&smoothed, 32, 32, 0.03);
        assert!(source[16 * 32 + 15] % 32 > 15);
    }
}
