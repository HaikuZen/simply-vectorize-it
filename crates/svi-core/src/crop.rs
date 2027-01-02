//! Ritaglio di un'area a quattro lati, raddrizzata in un rettangolo.
//!
//! Un foglio fotografato di sbieco è un quadrilatero qualsiasi: la prospettiva
//! che lo porta a un rettangolo è una sola, a meno delle proporzioni, che si
//! ricavano supponendo l'obiettivo di un telefono.

use crate::{Error, Limits, RgbaImage};

/// Distanza focale rispetto alla diagonale dell'immagine. Da sola la foto non la
/// dice, se il foglio è inclinato in una direzione sola; da un grandangolo a
/// un leggero ingrandimento le proporzioni sbagliano al più del 6% a 27 gradi.
const FOCAL: f64 = 0.7;

type Point = [f64; 2];

/// Area da ritagliare e giri da farle fare.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crop {
    /// In pixel dell'immagine, in senso orario da quello che finirà in alto a
    /// sinistra; `[0, 0]` è l'angolo del primo pixel, non il suo centro.
    pub corners: [Point; 4],
    /// Quarti di giro in senso orario, dopo il ritaglio.
    pub turns: u8,
}

fn distance(a: Point, b: Point) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    (d[0] * d[0] + d[1] * d[1]).sqrt()
}

/// Positivo se in `b` si gira in senso orario, con `y` verso il basso.
pub(crate) fn turn(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
}

/// Trasformazione dal quadrato di lato uno al quadrilatero: colonne dei vettori
/// `(x, y, w)` per le due coordinate e per l'origine.
struct Perspective([[f64; 3]; 3]);

impl Perspective {
    fn new(corners: [Point; 4]) -> Self {
        let [a, b, c, d] = corners;
        let s = [0, 1].map(|k| a[k] - b[k] + c[k] - d[k]);
        let (u, v) = ([b[0] - c[0], b[1] - c[1]], [d[0] - c[0], d[1] - c[1]]);
        let area = u[0] * v[1] - u[1] * v[0];
        let g = (s[0] * v[1] - s[1] * v[0]) / area;
        let h = (u[0] * s[1] - u[1] * s[0]) / area;
        Self([
            [b[0] - a[0] + g * b[0], b[1] - a[1] + g * b[1], g],
            [d[0] - a[0] + h * d[0], d[1] - a[1] + h * d[1], h],
            [a[0], a[1], 1.0],
        ])
    }

    fn at(&self, x: f64, y: f64) -> Point {
        let [p, q, r] = &self.0;
        let [x, y, w] = [0, 1, 2].map(|k| p[k] * x + q[k] * y + r[k]);
        [x / w, y / w]
    }

    /// Larghezza diviso altezza del rettangolo, visto da un obiettivo al centro
    /// dell'immagine.
    fn ratio(&self, width: f64, height: f64) -> f64 {
        let focal = FOCAL * (width * width + height * height).sqrt();
        let length = |n: [f64; 3]| {
            let x = n[0] - n[2] * width / 2.0;
            let y = n[1] - n[2] * height / 2.0;
            let z = n[2] * focal;
            (x * x + y * y + z * z).sqrt()
        };
        length(self.0[0]) / length(self.0[1])
    }
}

/// Pesi della cubica di Catmull-Rom: nei punti interi lascia i pixel intatti.
fn weights(t: f32) -> [f32; 4] {
    let (a, b) = (t * t, t * t * t);
    [
        0.5 * (2.0 * a - t - b),
        0.5 * (2.0 - 5.0 * a + 3.0 * b),
        0.5 * (t + 4.0 * a - 3.0 * b),
        0.5 * (b - a),
    ]
}

/// Immagine con lati doppi.
pub fn double<const K: usize>(pixels: &[[f32; K]], width: usize, height: usize) -> Vec<[f32; K]> {
    // I due pixel nuovi stanno a un quarto di pixel dal centro di quello vecchio.
    let sides = [(-2, weights(0.75)), (-1, weights(0.25))];
    // Pixel nuovo in posizione `to`, lungo una fila di `count` letta con `read`.
    let mix = |to: usize, count: usize, read: &dyn Fn(usize) -> [f32; K]| {
        let (first, weights) = sides[to % 2];
        let mut sum = [0.0; K];
        for (k, weight) in (0..).zip(weights) {
            let at = (to / 2) as isize + first + k;
            let c = read(at.clamp(0, count as isize - 1) as usize);
            (0..K).for_each(|n| sum[n] += c[n] * weight);
        }
        sum
    };
    let wide: Vec<[f32; K]> = pixels
        .chunks(width)
        .flat_map(|row| (0..2 * width).map(move |x| mix(x, width, &|at| row[at])))
        .collect();
    (0..4 * pixels.len())
        .map(|i| {
            let (x, y) = (i % (2 * width), i / (2 * width));
            mix(y, height, &|at| wide[at * 2 * width + x])
        })
        .collect()
}

impl RgbaImage {
    /// L'immagine intera, senza giri.
    pub fn whole(&self) -> [[f64; 2]; 4] {
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
    }

    /// Porta l'area a un rettangolo. I lati hanno la lunghezza di quelli scelti,
    /// quindi un'area già rettangolare conserva i propri pixel.
    pub fn crop(&self, crop: &Crop, limits: &Limits) -> Result<Self, Error> {
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        let corners = crop.corners;
        // Anche un valore che non è un numero resta fuori.
        let inside = |p: &Point| (0.0..=w).contains(&p[0]) && (0.0..=h).contains(&p[1]);
        if !corners.iter().all(inside) {
            return Err(Error::InvalidCrop("gli angoli devono stare sull'immagine"));
        }
        let side = |i: usize| distance(corners[i], corners[(i + 1) % 4]);
        let bend = |i: usize| turn(corners[i], corners[(i + 1) % 4], corners[(i + 2) % 4]);
        // In pixel: quanto un angolo sporge dalla retta tra i due vicini.
        let sharp = |i: usize| bend(i) > 0.5 * distance(corners[i], corners[(i + 2) % 4]);
        if (0..4).any(|i| side(i) < 1.0) || !(0..4).all(sharp) {
            return Err(Error::InvalidCrop(
                "gli angoli devono formare un'area a quattro lati, in senso orario",
            ));
        }

        let shape = Perspective::new(corners);
        let (wide, high) = (side(0).max(side(2)), side(1).max(side(3)));
        let ratio = shape.ratio(w, h);
        // Nessuno dei due lati perde dettagli.
        let (mut wide, mut high) = if wide > high * ratio {
            (wide, wide / ratio)
        } else {
            (high * ratio, high)
        };
        // Un'area molto di sbieco non deve diventare più grande della foto.
        let most = f64::from(limits.max_side);
        let shrink = (w * h / (wide * high)).sqrt().min(most / wide.max(high));
        if shrink < 1.0 {
            (wide, high) = (wide * shrink, high * shrink);
        }
        let size = |v: f64| (v.round() as u32).max(1);
        let (wide, high) = (size(wide), size(high));
        let turned = crop.turns % 2 == 1;
        let (columns, rows) = if turned { (high, wide) } else { (wide, high) };
        limits.check(columns, rows)?;

        let source: Vec<[f32; 4]> = self.premultiplied();
        let mut pixels = Vec::with_capacity(columns as usize * rows as usize * 4);
        for y in 0..rows {
            for x in 0..columns {
                // Il centro del pixel, riportato a prima dei giri.
                let u = (f64::from(x) + 0.5) / f64::from(columns);
                let v = (f64::from(y) + 0.5) / f64::from(rows);
                let (u, v) = match crop.turns % 4 {
                    0 => (u, v),
                    1 => (v, 1.0 - u),
                    2 => (1.0 - u, 1.0 - v),
                    _ => (1.0 - v, u),
                };
                pixels.extend(self.sample(&source, shape.at(u, v)));
            }
        }
        Self::new(columns, rows, pixels, limits)
    }

    fn premultiplied(&self) -> Vec<[f32; 4]> {
        let pixels = self.pixels.as_chunks::<4>().0.iter();
        pixels
            .map(|c| {
                let alpha = f32::from(c[3]) / 255.0;
                let [r, g, b] = [c[0], c[1], c[2]].map(|v| f32::from(v) * alpha);
                [r, g, b, f32::from(c[3])]
            })
            .collect()
    }

    /// Colore in un punto, dai sedici pixel più vicini.
    fn sample(&self, source: &[[f32; 4]], at: Point) -> [u8; 4] {
        let [x, y] = at.map(|v| v - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let across = weights((x - left) as f32);
        let down = weights((y - top) as f32);
        let near = |at: f64, k: usize, side: u32| {
            (at as i64 + k as i64 - 1).clamp(0, i64::from(side) - 1) as usize
        };
        let columns: [usize; 4] = std::array::from_fn(|k| near(left, k, self.width));
        let mut sum = [0.0f32; 4];
        for (j, weight) in down.into_iter().enumerate() {
            let row = near(top, j, self.height) * self.width as usize;
            for (column, across) in columns.iter().zip(across) {
                let c = source[row + column];
                (0..4).for_each(|k| sum[k] += c[k] * across * weight);
            }
        }
        let alpha = sum[3].round().clamp(0.0, 255.0);
        if alpha == 0.0 {
            return [0; 4];
        }
        let color = |v: f32| (v * 255.0 / alpha).round().clamp(0.0, 255.0) as u8;
        [color(sum[0]), color(sum[1]), color(sum[2]), alpha as u8]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> RgbaImage {
        let pixels = (0..width * height).flat_map(|i| color(i % width, i / width));
        RgbaImage::new(width, height, pixels.collect(), &Limits::default()).unwrap()
    }

    fn noise(width: u32, height: u32) -> RgbaImage {
        image(width, height, |x, y| {
            let v = x.wrapping_mul(7919) ^ y.wrapping_mul(104_729);
            [v as u8, (v >> 3) as u8, (v >> 5) as u8, 255]
        })
    }

    fn cut(image: &RgbaImage, corners: [Point; 4], turns: u8) -> Result<RgbaImage, Error> {
        image.crop(&Crop { corners, turns }, &Limits::default())
    }

    #[test]
    fn rectangles_keep_their_pixels() {
        let image = noise(61, 47);
        assert_eq!(cut(&image, image.whole(), 0).unwrap(), image);
        let part = cut(
            &image,
            [[7.0, 5.0], [40.0, 5.0], [40.0, 30.0], [7.0, 30.0]],
            0,
        );
        let part = part.unwrap();
        assert_eq!((part.width, part.height), (33, 25));
        for y in 0..25 {
            let from = ((y + 5) * 61 + 7) * 4;
            assert_eq!(
                part.pixels[y * 33 * 4..][..33 * 4],
                image.pixels[from..from + 33 * 4]
            );
        }
    }

    #[test]
    fn quarter_turns_are_exact() {
        let image = noise(30, 20);
        let once = cut(&image, image.whole(), 1).unwrap();
        assert_eq!((once.width, once.height), (20, 30));
        // L'angolo in alto a sinistra passa in alto a destra.
        assert_eq!(once.pixels[19 * 4..20 * 4], image.pixels[..4]);
        let mut back = image.clone();
        for _ in 0..4 {
            back = cut(&back, back.whole(), 1).unwrap();
        }
        assert_eq!(back, image);
        let half = cut(&once, once.whole(), 1).unwrap();
        assert_eq!(cut(&image, image.whole(), 2).unwrap(), half);
    }

    /// Un rettangolo largo il doppio visto da un obiettivo inclinato.
    fn tilted(focal: f64, across: f64, down: f64) -> [Point; 4] {
        [[-2.0, -1.0], [2.0, -1.0], [2.0, 1.0], [-2.0, 1.0]].map(|[x, y]| {
            let depth = 6.0 + across * x + down * y;
            [600.0 + focal * x / depth, 450.0 + focal * y / depth]
        })
    }

    #[test]
    fn proportions_survive_the_tilt() {
        let image = image(1200, 900, |_, _| [255; 4]);
        // Dal grandangolo di un telefono a un leggero ingrandimento.
        for focal in [0.55, 0.7, 0.9].map(|f| f * 1500.0) {
            for (across, down) in [(0.0, 0.0), (0.0, 0.5), (0.4, 0.0), (0.3, -0.4)] {
                let straight = cut(&image, tilted(focal, across, down), 0).unwrap();
                let ratio = f64::from(straight.width) / f64::from(straight.height);
                // `x` e `y` restano sul piano della foto: il foglio vero è più lungo.
                let real = 2.0 * ((1.0 + across * across) / (1.0 + down * down)).sqrt();
                let error = ratio / real - 1.0;
                assert!(error.abs() < 0.07, "{focal} {across} {down}: {error}");
            }
        }
    }

    #[test]
    fn points_land_where_the_perspective_says() {
        // Una croce a tre ottavi di una e a un quarto dell'altra dimensione.
        let corners = tilted(1050.0, 0.3, 0.4);
        let shape = Perspective::new(corners);
        let mark = shape.at(0.375, 0.25);
        let image = image(1200, 900, |x, y| {
            let near = distance(mark, [f64::from(x) + 0.5, f64::from(y) + 0.5]) < 6.0;
            if near { [0, 0, 0, 255] } else { [255; 4] }
        });
        let straight = cut(&image, corners, 0).unwrap();
        let (mut sum, mut count) = ([0.0; 2], 0.0);
        for (i, c) in straight.pixels.as_chunks::<4>().0.iter().enumerate() {
            let weight = 1.0 - f64::from(c[0]) / 255.0;
            sum[0] += weight * ((i % straight.width as usize) as f64 + 0.5);
            sum[1] += weight * ((i / straight.width as usize) as f64 + 0.5);
            count += weight;
        }
        let expected = [
            0.375 * f64::from(straight.width),
            0.25 * f64::from(straight.height),
        ];
        assert!(distance(sum.map(|v| v / count), expected) < 0.2);
    }

    #[test]
    fn transparent_pixels_do_not_bleed() {
        let image = image(
            40,
            40,
            |x, _| if x < 20 { [0; 4] } else { [200, 40, 40, 255] },
        );
        let corners = [[3.0, 2.0], [38.0, 4.0], [36.0, 37.0], [2.0, 33.0]];
        let straight = cut(&image, corners, 0).unwrap();
        for c in straight.pixels.as_chunks::<4>().0 {
            assert!(c[3] < 8 || c[0].abs_diff(200) < 24, "{c:?}");
        }
    }

    #[test]
    fn wrong_corners_are_errors() {
        let image = noise(50, 40);
        let [a, b, c, d] = image.whole();
        let wrong = [
            [[-1.0, 0.0], b, c, d],
            [[f64::NAN, 0.0], b, c, d],
            [a, [50.5, 0.0], c, d],
            [a, [f64::INFINITY, 0.0], c, d],
            // Antiorario, incrociato, con una rientranza, degenere.
            [a, d, c, b],
            [a, c, b, d],
            [a, b, [10.0, 8.0], d],
            [a, b, b, d],
            [a; 4],
            [a, [25.0, 0.0], b, d],
        ];
        for corners in wrong {
            assert!(cut(&image, corners, 0).is_err(), "{corners:?}");
        }
    }

    #[test]
    fn extreme_areas_stay_small() {
        for (w, h) in [(1, 1), (2, 1), (1, 500), (300, 200)] {
            let image = noise(w, h);
            for turns in 0..=5 {
                cut(&image, image.whole(), turns).unwrap();
            }
        }
        // Quasi di taglio.
        let image = noise(300, 200);
        let corners = [[140.0, 0.0], [143.0, 0.0], [300.0, 200.0], [0.0, 200.0]];
        let straight = cut(&image, corners, 0).unwrap();
        assert!(straight.pixels.len() <= image.pixels.len() * 11 / 10);
    }
}
