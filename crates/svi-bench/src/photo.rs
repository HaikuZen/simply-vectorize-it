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

/// Rumore che cambia ogni `size` pixel e sfuma tra un punto e l'altro.
fn blotch(x: f32, y: f32, size: f32, seed: u32) -> f32 {
    let (x, y) = (x / size, y / size);
    let (cx, cy) = (x.floor(), y.floor());
    let (tx, ty) = (smooth(x - cx), smooth(y - cy));
    // Attorno alla foto dritta le coordinate sono negative.
    let cell = |c: f32, d: u32| (c as i32 as u32).wrapping_add(d);
    let at = |dx: u32, dy: u32| noise(cell(cx, dx), cell(cy, dy), seed);
    let row = |dy| at(0, dy) * (1.0 - tx) + at(1, dy) * tx;
    row(0) * (1.0 - ty) + row(1) * ty
}

/// La matita lascia segni più o meno scuri secondo la pressione, e salta i punti in
/// cui la carta è più bassa. Il colore dato è quello medio del tratto.
fn rubbed(x: f32, y: f32, drawn: [f32; 3]) -> [f32; 3] {
    let pressure = 1.0 + 0.3 * blotch(x, y, 34.0, 11) + 0.15 * blotch(x, y, 9.0, 12);
    let tooth =
        1.0 + 0.45 * blotch(x, y, 1.9, 13) + 0.2 * noise(x as i32 as u32, y as i32 as u32, 14);
    // Una cancellatura lascia un alone.
    let (dx, dy) = ((x - 500.0) / 150.0, (y - 330.0) / 60.0);
    let smudge = 0.07 * smooth(1.3 - dx * dx - dy * dy) * (1.0 + 0.5 * blotch(x, y, 6.0, 15));
    drawn.map(|c| ((1.0 - (1.0 - c) * pressure * tooth) * (1.0 - smudge)).clamp(0.12, 1.0))
}

/// Il disegno e il foglio su cui sta, appoggiato su un tavolo.
struct Scene {
    ink: Vec<[u8; 3]>,
    width: usize,
    height: usize,
    light: Light,
    pencil: bool,
}

impl Scene {
    /// Colore in un punto della foto dritta, con il disegno in quel punto.
    fn at(&self, px: f32, py: f32, drawn: [f32; 3]) -> [f32; 3] {
        let drawn = if self.pencil {
            rubbed(px, py, drawn)
        } else {
            drawn
        };
        let (w, h, light) = (self.width, self.height, self.light);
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
        let grain = 1.0 + 0.4 * light.grain() * (blotch(px, py, 23.0, 1) + blotch(px, py, 5.0, 2));
        let sheet = [0.97, 0.96, 0.93];
        let wood = 1.0 + 0.12 * blotch(px * 0.06, py, 6.0, 3) + 0.06 * blotch(px * 0.2, py, 2.0, 4);
        // Il foglio fa ombra sul tavolo.
        let wood = wood * (1.0 - 0.45 * (1.0 + inside.min(0.0) / 14.0).clamp(0.0, 1.0));
        let (lit, table) = (light.at(u, v), light.table());
        [0, 1, 2].map(|k| {
            // Anche l'inchiostro più scuro riflette un poco.
            let on_sheet = (0.06 + 0.94 * drawn[k]) * sheet[k] * grain;
            (on_sheet * paper + table[k] * wood * (1.0 - paper)) * lit[k]
        })
    }

    fn ink(&self, x: f32, y: f32) -> [f32; 3] {
        // Bilineare; fuori dal disegno la carta è bianca.
        let (left, top) = (x.floor(), y.floor());
        let (tx, ty) = (x - left, y - top);
        let pixel = |dx: f32, dy: f32| {
            let (x, y) = (left + dx, top + dy);
            if x < 0.0 || y < 0.0 || x >= self.width as f32 || y >= self.height as f32 {
                return [1.0; 3];
            }
            self.ink[y as usize * self.width + x as usize].map(|c| f32::from(c) / 255.0)
        };
        let (a, b, c, d) = (
            pixel(0.0, 0.0),
            pixel(1.0, 0.0),
            pixel(0.0, 1.0),
            pixel(1.0, 1.0),
        );
        [0, 1, 2].map(|k| {
            (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty
        })
    }
}

/// Fotografa il disegno, che riempie un foglio appoggiato su un tavolo.
pub fn shoot(drawing: &Raster, light: Light, pencil: bool) -> Vec<u8> {
    let (w, h) = (drawing.width, drawing.height);
    let scene = Scene {
        ink: drawing.over(255),
        width: w,
        height: h,
        light,
        pencil,
    };
    let photo = (0..w * h)
        .map(|i| {
            let drawn = scene.ink[i].map(|c| f32::from(c) / 255.0);
            scene.at((i % w) as f32, (i / w) as f32, drawn)
        })
        .collect::<Vec<_>>();
    develop(&photo, w, light)
}

/// Lato della foto di sbieco: il foglio ne occupa quanto nella foto dritta.
pub const TILTED: u32 = 1216;

/// Posizione nella foto di sbieco di un punto della foto dritta, tra 0 e 1, come
/// la vede un telefono inclinato da una parte e in avanti. Le prime due coordinate
/// vanno divise per la terza, la distanza.
fn lifted(u: f64, v: f64) -> [f64; 3] {
    let (x, y) = (u - 0.5, v - 0.5);
    // Il foglio è anche girato di poco: seno e coseno di un angolo noto.
    let (x, y) = (0.96 * x - 0.28 * y, 0.28 * x + 0.96 * y);
    // Inclinato di circa 24 gradi in avanti e 12 di lato.
    let depth = 1.45 - 0.42 * y + 0.2 * x;
    let (x, y) = (0.98 * x, 0.91 * y + 0.09 * x);
    let [x, y] = [x, y].map(|t| f64::from(TILTED) * (0.5 * depth + 0.88 * t));
    [x, y, depth]
}

fn tilt([u, v]: [f64; 2]) -> [f64; 2] {
    let [x, y, depth] = lifted(u, v);
    [x / depth, y / depth]
}

/// Dove finiscono nella foto di sbieco gli angoli della foto dritta.
pub fn frame() -> [[f64; 2]; 4] {
    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(tilt)
}

/// Angoli del foglio nella foto dritta, in parti del lato.
pub const SHEET: [[f64; 2]; 4] = [
    [0.0352, 0.0303],
    [0.9648, 0.0377],
    [0.9573, 0.968],
    [0.0408, 0.968],
];

/// Gli stessi nella foto di sbieco, in pixel.
pub fn tilted_sheet() -> [[f64; 2]; 4] {
    SHEET.map(tilt)
}

/// La stessa scena fotografata di sbieco.
pub fn shoot_tilted(drawing: &Raster, light: Light, pencil: bool) -> Vec<u8> {
    let (w, h) = (drawing.width, drawing.height);
    let scene = Scene {
        ink: drawing.over(255),
        width: w,
        height: h,
        light,
        pencil,
    };
    let side = TILTED as usize;
    let back = inverse();
    let photo: Vec<[f32; 3]> = (0..side * side)
        .map(|i| {
            let mut sum = [0.0; 3];
            // Quattro punti per pixel: i tratti sottili restano interi.
            for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (x, y) = ((i % side) as f64 + dx, (i / side) as f64 + dy);
                let [a, b, c] = back.map(|r: [f64; 3]| r[0] * x + r[1] * y + r[2]);
                let px = (a / c * w as f64) as f32 - 0.5;
                let py = (b / c * h as f64) as f32 - 0.5;
                let color = scene.at(px, py, scene.ink(px, py));
                (0..3).for_each(|k| sum[k] += color[k] / 4.0);
            }
            sum
        })
        .collect();
    develop(&photo, side, light)
}

/// Inversa di `tilt`, righe di una matrice a meno di un fattore.
fn inverse() -> [[f64; 3]; 3] {
    // Le colonne: la trasformazione è lineare prima della divisione.
    let c = lifted(0.0, 0.0);
    let (a, b) = (lifted(1.0, 0.0), lifted(0.0, 1.0));
    let (a, b) = (
        [0, 1, 2].map(|k| a[k] - c[k]),
        [0, 1, 2].map(|k| b[k] - c[k]),
    );
    let cross = |p: [f64; 3], q: [f64; 3]| {
        [
            p[1] * q[2] - p[2] * q[1],
            p[2] * q[0] - p[0] * q[2],
            p[0] * q[1] - p[1] * q[0],
        ]
    };
    [cross(b, c), cross(c, a), cross(a, b)]
}

/// L'obiettivo sfuma un poco, il sensore aggiunge rumore.
fn develop(photo: &[[f32; 3]], w: usize, light: Light) -> Vec<u8> {
    let h = photo.len() / w;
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
