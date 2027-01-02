//! Finte fotografie di disegni su carta, di cui si conosce il vettoriale.
//!
//! Solo somme, prodotti e radici: i pixel non dipendono dalla macchina.

use crate::raster::Raster;

/// Lato dell'immagine.
pub const SIZE: u32 = 768;

/// Luce della stanza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    /// Chiara da un lato, con un'ombra fredda e sfumata dall'altro.
    Window,
    /// Calda e più debole lontano dal centro, con grana evidente.
    Lamp,
}

impl Light {
    pub const ALL: [Self; 2] = [Self::Window, Self::Lamp];

    pub fn name(self) -> &'static str {
        match self {
            Self::Window => "finestra",
            Self::Lamp => "lampada",
        }
    }

    /// Luce in un punto, con le coordinate tra 0 e 1.
    fn at(self, x: f32, y: f32) -> [f32; 3] {
        match self {
            Self::Window => {
                let shade = smooth((x + 0.35 * y - 0.72 + 0.03 * wave(3.0 * y)) / 0.16);
                let base = 0.95 - 0.12 * y - 0.05 * x;
                [0.24, 0.2, 0.14].map(|k| base * (1.0 - k * shade))
            }
            Self::Lamp => {
                let (dx, dy) = (x - 0.4, y - 0.35);
                let fall = 1.0 / (1.0 + 0.9 * (dx * dx + dy * dy));
                [0.98, 0.93, 0.82].map(|k| k * fall * fall)
            }
        }
    }

    fn grain(self) -> f32 {
        match self {
            Self::Window => 0.018,
            Self::Lamp => 0.032,
        }
    }

    fn table(self) -> [f32; 3] {
        match self {
            Self::Window => [0.72, 0.55, 0.38],
            Self::Lamp => [0.3, 0.24, 0.2],
        }
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Onda tra -1 e 1, di periodo 1.
fn wave(t: f32) -> f32 {
    let t = t - t.floor();
    let arc = |t: f32| 16.0 * t * (0.5 - t);
    if t < 0.5 { arc(t) } else { -arc(t - 0.5) }
}

/// Rumore ripetibile tra -1 e 1.
fn noise(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(y.wrapping_mul(0x85eb_ca77))
        .wrapping_add(seed.wrapping_mul(0xc2b2_ae3d));
    for shift in [15, 13, 16] {
        h = (h ^ (h >> shift)).wrapping_mul(0x27d4_eb2f);
    }
    (h >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

/// Rumore che cambia ogni `cell` pixel e sfuma tra un punto e l'altro.
fn blotch(x: f32, y: f32, cell: f32, seed: u32) -> f32 {
    let (x, y) = (x / cell, y / cell);
    let (cx, cy) = (x.floor(), y.floor());
    let (tx, ty) = (smooth(x - cx), smooth(y - cy));
    let at = |dx: u32, dy: u32| noise(cx as u32 + dx, cy as u32 + dy, seed);
    let row = |dy| at(0, dy) * (1.0 - tx) + at(1, dy) * tx;
    row(0) * (1.0 - ty) + row(1) * ty
}

/// Fotografa il disegno, che riempie un foglio appoggiato su un tavolo.
pub fn shoot(drawing: &Raster, light: Light) -> Vec<u8> {
    let (w, h) = (drawing.width, drawing.height);
    let ink = drawing.over(255);
    let mut photo = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32, y as f32);
            let (u, v) = (px / w as f32, py / h as f32);
            // Distanza dal lato più vicino del foglio, appena curvo e inclinato.
            let inside = [
                u - 0.035 - 0.006 * v,
                0.965 - 0.008 * v - u,
                v - 0.03 - 0.008 * u,
                0.968 - 0.005 * wave(0.5 * u) - v,
            ]
            .into_iter()
            .fold(f32::INFINITY, f32::min)
                * w as f32;
            let paper = (inside + 0.5).clamp(0.0, 1.0);
            let grain =
                1.0 + 0.4 * light.grain() * (blotch(px, py, 23.0, 1) + blotch(px, py, 5.0, 2));
            let drawn = ink[y * w + x].map(|c| f32::from(c) / 255.0);
            let sheet = [0.97, 0.96, 0.93];
            let wood =
                1.0 + 0.12 * blotch(px * 0.06, py, 6.0, 3) + 0.06 * blotch(px * 0.2, py, 2.0, 4);
            // Il foglio fa ombra sul tavolo.
            let wood = wood * (1.0 - 0.45 * (1.0 + inside.min(0.0) / 14.0).clamp(0.0, 1.0));
            let (lit, table) = (light.at(u, v), light.table());
            photo.push([0, 1, 2].map(|k| {
                // Anche l'inchiostro più scuro riflette un poco.
                let on_sheet = (0.06 + 0.94 * drawn[k]) * sheet[k] * grain;
                (on_sheet * paper + table[k] * wood * (1.0 - paper)) * lit[k]
            }));
        }
    }
    // L'obiettivo sfuma un poco, il sensore aggiunge rumore.
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0.0; 3];
            for (dy, a) in [(0, 1.0), (1, 4.0), (2, 1.0)] {
                for (dx, b) in [(0, 1.0), (1, 4.0), (2, 1.0)] {
                    let row = (y + dy).saturating_sub(1).min(h - 1);
                    let c = photo[row * w + (x + dx).saturating_sub(1).min(w - 1)];
                    (0..3).for_each(|k| sum[k] += c[k] * a * b / 36.0);
                }
            }
            for (k, c) in sum.into_iter().enumerate() {
                let noise = 0.35 * light.grain() * noise(x as u32, y as u32, 5 + k as u32);
                out.push(((c + noise).clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    out
}
