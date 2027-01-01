//! Riconoscimento dei pixel di anti-aliasing.
//!
//! Un pixel di bordo è una miscela dei due colori che separa. Qui lo si
//! sostituisce con quello prevalente, così non genera colori né regioni propri.
//! La copertura serve ancora dopo, per la posizione del bordo: `edge` la
//! ricava dall'immagine originale.

use crate::RgbaImage;

/// Colore premoltiplicato per l'alfa, tra 0 e 1. L'anti-aliasing mescola quasi
/// sempre in questo spazio, non in quello percettivo né in quello lineare.
pub type Blend = [f32; 4];

pub fn blend([r, g, b, a]: [u8; 4]) -> Blend {
    let alpha = f32::from(a) / 255.0;
    let c = |v: u8| f32::from(v) / 255.0 * alpha;
    [c(r), c(g), c(b), alpha]
}

pub fn unblend(c: &Blend) -> [u8; 4] {
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    let alpha = c[3].clamp(0.0, 1.0);
    if byte(alpha) == 0 {
        return [0; 4];
    }
    [c[0] / alpha, c[1] / alpha, c[2] / alpha, alpha].map(byte)
}

/// Differenza massima per canale tra pixel di una stessa zona piatta.
const FLAT: f32 = 4.5 / 255.0;
/// Distanza massima di una miscela dal segmento che unisce i due colori.
const RESIDUAL: f32 = 0.03;
/// Colori più vicini di così non si distinguono abbastanza da stimare una
/// copertura.
const CONTRAST: f32 = 0.06;
/// Copertura minima di un tratto sottile che non raggiunge mai la metà.
const RIDGE: f32 = 0.3;
/// Raggio in cui cercare i due colori di una miscela.
const REACH: isize = 2;
/// Colori propri cercati in ogni gruppo di pixel senza zone piatte.
const MAX_THIN: usize = 8;
/// Colori dell'immagine provati come sfondo che traspare.
const MAX_UNDER: usize = 6;

/// Quota di `a` nel colore `c`, dove `b` ne è il resto, e distanza dal segmento.
pub fn coverage(c: &Blend, a: &Blend, b: &Blend) -> (f32, f32) {
    let (mut dot, mut norm) = (0.0, 0.0);
    for i in 0..4 {
        dot += (c[i] - b[i]) * (a[i] - b[i]);
        norm += (a[i] - b[i]) * (a[i] - b[i]);
    }
    let t = if norm > 0.0 { dot / norm } else { 0.0 };
    let gap: f32 = (0..4)
        .map(|i| (b[i] + (a[i] - b[i]) * t - c[i]).powi(2))
        .sum();
    (t, gap.sqrt())
}

/// Come `coverage`, ma per due forme sfumate una sull'altra lungo lo stesso
/// bordo: nei pixel comuni traspare un terzo colore. Con `a` sotto e `b` sopra,
/// il risultato è `b·(1-s) + a·s² + under·s·(1-s)`. Succede tra forme
/// affiancate, con lo sfondo, e dove una copre esattamente il bordo dell'altra.
pub fn leaking(c: &Blend, a: &Blend, b: &Blend, under: &Blend) -> (f32, f32) {
    let t = coverage(c, a, b).0;
    let u = coverage(under, a, b).0;
    // (1-u)·s² + u·s - t = 0, dalla proiezione sul segmento tra i due colori.
    let (q, root) = (1.0 - u, (u * u + 4.0 * (1.0 - u) * t).max(0.0).sqrt());
    let solutions = if q.abs() < 1e-4 {
        [t, t]
    } else {
        [(-u + root) / (2.0 * q), (-u - root) / (2.0 * q)]
    };
    let mut best = (0.0, f32::INFINITY);
    for s in solutions {
        let s = s.clamp(0.0, 1.0);
        let gap = (0..4)
            .map(|i| (b[i] * (1.0 - s) + a[i] * s * s + under[i] * s * (1.0 - s) - c[i]).powi(2))
            .sum::<f32>()
            .sqrt();
        if gap < best.1 {
            best = (s, gap);
        }
    }
    best
}

pub fn distance(a: &Blend, b: &Blend) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt()
}

struct Field {
    width: usize,
    height: usize,
    colors: Vec<Blend>,
    flat: Vec<bool>,
    /// Colori che possono trasparire tra due forme.
    under: Vec<Blend>,
}

/// Pixel dell'immagine con le miscele sostituite dal colore prevalente.
pub fn resolve(image: &RgbaImage) -> Vec<[u8; 4]> {
    let raw = image.pixels().as_chunks::<4>().0;
    let field = Field::new(raw, image.width() as usize, image.height() as usize);
    // Pixel da cui ognuno prende il colore.
    let mut source: Vec<u32> = (0..raw.len() as u32).collect();
    let mut open = vec![false; raw.len()];
    for i in 0..raw.len() {
        if field.flat[i] {
            continue;
        }
        let near = field.flat_colors(i);
        match field.explain(i, &near) {
            Some(from) => source[i] = from as u32,
            None => open[i] = true,
        }
    }
    field.follow(&mut open, &mut source);
    field.resolve_thin(&mut open, &mut source);
    source.into_iter().map(|i| raw[i as usize]).collect()
}

/// Bianco, trasparente e i colori piatti più estesi.
fn backdrops(raw: &[[u8; 4]], flat: &[bool]) -> Vec<Blend> {
    let mut colors: Vec<[u8; 4]> = raw
        .iter()
        .zip(flat)
        .filter(|(_, flat)| **flat)
        .map(|(c, _)| *c)
        .collect();
    colors.sort_unstable();
    let mut runs: Vec<(usize, [u8; 4])> = colors
        .chunk_by(|a, b| a == b)
        .map(|run| (run.len(), run[0]))
        .collect();
    runs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut out = vec![blend([255; 4]), blend([0; 4])];
    for (_, color) in runs.into_iter().take(64) {
        let color = blend(color);
        if out.len() < 2 + MAX_UNDER && out.iter().all(|c| distance(c, &color) > CONTRAST) {
            out.push(color);
        }
    }
    out
}

impl Field {
    fn new(raw: &[[u8; 4]], width: usize, height: usize) -> Self {
        let colors: Vec<Blend> = raw.iter().map(|&p| blend(p)).collect();
        let same = |i: usize, j: usize| {
            colors[i]
                .iter()
                .zip(&colors[j])
                .all(|(a, b)| (a - b).abs() <= FLAT)
        };
        // Un bordo sfumato può avere pixel uguali in fila, ma non in quadrato.
        let mut flat = vec![false; raw.len()];
        for y in 1..height {
            for x in 1..width {
                let d = y * width + x;
                let block = [d - width - 1, d - width, d - 1, d];
                if (1..4).all(|k| (0..k).all(|j| same(block[j], block[k]))) {
                    block.iter().for_each(|&i| flat[i] = true);
                }
            }
        }
        Self {
            width,
            height,
            under: backdrops(raw, &flat),
            colors,
            flat,
        }
    }

    fn neighbor(&self, i: usize, dx: isize, dy: isize) -> Option<usize> {
        let x = (i % self.width).checked_add_signed(dx)?;
        let y = (i / self.width).checked_add_signed(dy)?;
        (x < self.width && y < self.height).then(|| y * self.width + x)
    }

    /// Un pixel per ogni colore piatto nei dintorni, dal più vicino.
    fn flat_colors(&self, i: usize) -> Vec<(usize, isize)> {
        let mut out: Vec<(usize, isize)> = Vec::new();
        for ring in 1..=REACH {
            for dy in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dy.abs()) != ring {
                        continue;
                    }
                    let Some(j) = self.neighbor(i, dx, dy).filter(|&j| self.flat[j]) else {
                        continue;
                    };
                    if out
                        .iter()
                        .all(|&(k, _)| distance(&self.colors[j], &self.colors[k]) > CONTRAST / 2.0)
                    {
                        out.push((j, ring));
                    }
                }
            }
        }
        out
    }

    /// Pixel da cui prendere il colore, se `i` è uguale a una zona accanto o è
    /// una miscela di due zone vicine.
    fn explain(&self, i: usize, near: &[(usize, isize)]) -> Option<usize> {
        let c = &self.colors[i];
        if near
            .iter()
            .any(|&(j, ring)| ring == 1 && distance(c, &self.colors[j]) <= RESIDUAL / 2.0)
        {
            return Some(i);
        }
        let mut best: Option<(f32, usize, usize, f32)> = None;
        for (n, &(a, _)) in near.iter().enumerate() {
            for &(b, _) in &near[..n] {
                if let Some((t, gap)) = self.mixture(i, a, b)
                    && self.reaches(i, a, b, t)
                    && self.reaches(i, b, a, 1.0 - t)
                    && best.is_none_or(|(g, ..)| gap < g)
                {
                    best = Some((gap, a, b, t));
                }
            }
        }
        if let Some((_, a, b, t)) = best {
            return Some(self.prevailing(i, a, b, t));
        }
        for &(a, _) in near {
            for &(b, _) in near {
                if a == b || distance(&self.colors[a], &self.colors[b]) < CONTRAST {
                    continue;
                }
                let direct = coverage(c, &self.colors[a], &self.colors[b]).0;
                for under in &self.under {
                    let (t, gap) = leaking(c, &self.colors[a], &self.colors[b], under);
                    if best.is_none_or(|(g, ..)| gap < g)
                        && gap <= RESIDUAL
                        && self.reaches(i, a, b, direct)
                        && self.reaches(i, b, a, 1.0 - direct)
                    {
                        best = Some((gap, a, b, t));
                    }
                }
            }
        }
        best.map(|(_, a, b, t)| if t >= 0.5 { a } else { b })
    }

    /// In un angolo stretto la zona piatta può essere lontana: la si raggiunge un
    /// passo alla volta, passando dai pixel accanto già spiegati.
    fn follow(&self, open: &mut [bool], source: &mut [u32]) {
        let mut waiting: Vec<usize> = (0..open.len()).filter(|&i| open[i]).collect();
        loop {
            let found: Vec<(usize, usize)> = waiting
                .iter()
                .filter_map(|&i| Some((i, self.beside(i, open, source)?)))
                .collect();
            if found.is_empty() {
                return;
            }
            for (i, from) in found {
                open[i] = false;
                source[i] = from as u32;
            }
            waiting.retain(|&i| open[i]);
        }
    }

    fn beside(&self, i: usize, open: &[bool], source: &[u32]) -> Option<usize> {
        let near: Vec<(usize, usize)> = (0..9)
            .filter(|&k| k != 4)
            .filter_map(|k| self.neighbor(i, k % 3 - 1, k / 3 - 1))
            .filter(|&j| !open[j])
            .map(|j| (j, source[j] as usize))
            .collect();
        let mut best: Option<(f32, usize, usize, f32)> = None;
        for &(j, a) in &near {
            for &(k, b) in &near {
                if let Some((t, gap)) = self.mixture(i, a, b)
                    && coverage(&self.colors[j], &self.colors[a], &self.colors[b]).0 >= t - 0.02
                    && coverage(&self.colors[k], &self.colors[a], &self.colors[b]).0 <= t + 0.02
                    && best.is_none_or(|(g, ..)| gap < g)
                {
                    best = Some((gap, a, b, t));
                }
            }
        }
        best.map(|(_, a, b, t)| self.prevailing(i, a, b, t))
    }

    fn mixture(&self, i: usize, a: usize, b: usize) -> Option<(f32, f32)> {
        let (a, b) = (&self.colors[a], &self.colors[b]);
        if distance(a, b) < CONTRAST {
            return None;
        }
        let (t, gap) = coverage(&self.colors[i], a, b);
        (gap <= RESIDUAL && (-0.05..=1.05).contains(&t)).then_some((t, gap))
    }

    /// La quota di `a` cresce, o almeno non cala, andando da `i` verso una sua
    /// zona piatta. Altrimenti `i` è un dettaglio a sé, vicino ad `a` per caso.
    fn reaches(&self, i: usize, a: usize, b: usize, t: f32) -> bool {
        let (a, b) = (&self.colors[a], &self.colors[b]);
        let grows = |dx: isize, dy: isize| {
            self.neighbor(i, dx, dy)
                .is_some_and(|j| coverage(&self.colors[j], a, b).0 >= t - 0.02)
        };
        (-REACH..=REACH).any(|dy| {
            (-REACH..=REACH).any(|dx| {
                self.neighbor(i, dx, dy)
                    .is_some_and(|j| self.flat[j] && distance(&self.colors[j], a) <= CONTRAST / 2.0)
                    && (dx.abs().max(dy.abs()) < 2
                        || grows(dx / 2, dy / 2)
                        || grows(dx - dx / 2, dy - dy / 2))
            })
        })
    }

    /// Tra `a`, presente per una quota `t`, e `b`. Un tratto più sottile di un
    /// pixel non arriva a metà: vince lo stesso se è il punto in cui è più
    /// intenso, altrimenti si spezzerebbe.
    fn prevailing(&self, i: usize, a: usize, b: usize, t: f32) -> usize {
        let (major, minor, share) = if t >= 0.5 { (a, b, 1.0 - t) } else { (b, a, t) };
        if share < RIDGE {
            return major;
        }
        // Oltre il margine dell'immagine si suppone che tutto continui uguale.
        let at = |dx: isize, dy: isize| {
            self.neighbor(i, dx, dy).map_or(share, |j| {
                coverage(&self.colors[j], &self.colors[minor], &self.colors[major]).0
            })
        };
        let ridge = |dx: isize, dy: isize| {
            let below = |k: isize| at(k * dx, k * dy) < share - 0.02;
            // A cavallo di due pixel uguali vince il primo.
            let tie = (at(dx, dy) - share).abs() <= 0.02 && below(2);
            below(-1) && (below(1) || tie)
        };
        if ridge(1, 0) || ridge(0, 1) {
            minor
        } else {
            major
        }
    }

    /// Tratti e dettagli troppo sottili per avere una zona piatta. In ogni
    /// gruppo di pixel rimasti il colore più lontano dagli sfondi è quello del
    /// tratto, e gli altri si provano come sue miscele.
    fn resolve_thin(&self, open: &mut [bool], source: &mut [u32]) {
        let mut stack = Vec::new();
        for seed in 0..open.len() {
            if !open[seed] {
                continue;
            }
            let mut group = Vec::new();
            open[seed] = false;
            stack.push(seed);
            while let Some(i) = stack.pop() {
                let near = self.flat_colors(i);
                let far = near
                    .iter()
                    .map(|&(j, _)| distance(&self.colors[i], &self.colors[j]))
                    .fold(f32::INFINITY, f32::min);
                group.push((i, near, far));
                for (dx, dy) in [
                    (-1, -1),
                    (0, -1),
                    (1, -1),
                    (-1, 0),
                    (1, 0),
                    (-1, 1),
                    (0, 1),
                    (1, 1),
                ] {
                    if let Some(j) = self.neighbor(i, dx, dy).filter(|&j| open[j]) {
                        open[j] = false;
                        stack.push(j);
                    }
                }
            }
            // Senza sfondi vicini la distanza non dice nulla: si parte dagli altri.
            group.sort_by(|a, b| {
                let key = |far: f32| if far.is_finite() { far } else { -1.0 };
                key(b.2).total_cmp(&key(a.2)).then(a.0.cmp(&b.0))
            });
            let mut thin: Vec<(usize, isize)> = Vec::new();
            while thin.len() < MAX_THIN && !group.is_empty() {
                let (leader, ..) = group.remove(0);
                thin.push((leader, 1));
                group.retain(|(i, near, _)| {
                    let same = distance(&self.colors[*i], &self.colors[leader]) <= RESIDUAL;
                    let best = near
                        .iter()
                        .chain(&thin[..thin.len() - 1])
                        .filter_map(|&(b, _)| Some((self.mixture(*i, leader, b)?, b)))
                        .filter(|&((t, _), b)| {
                            !self.flat[b] || self.reaches(*i, b, leader, 1.0 - t)
                        })
                        .min_by(|a, b| a.0.1.total_cmp(&b.0.1));
                    source[*i] = match best {
                        _ if same => leader,
                        Some(((t, _), b)) => self.prevailing(*i, leader, b, t),
                        None => return true,
                    } as u32;
                    false
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;

    fn resolved(width: u32, pixels: &[u8]) -> Vec<u8> {
        let data: Vec<u8> = pixels.iter().flat_map(|&v| [v, v, v, 255]).collect();
        let height = pixels.len() as u32 / width;
        let image = RgbaImage::new(width, height, data, &Limits::default()).unwrap();
        resolve(&image).into_iter().map(|p| p[0]).collect()
    }

    #[test]
    fn mixed_pixels_take_the_prevailing_color() {
        let row = [255, 255, 200, 0, 0, 0];
        let out = resolved(6, &row.repeat(4));
        assert_eq!(out, [255, 255, 255, 0, 0, 0].repeat(4));
        let row = [255, 255, 60, 0, 0, 0];
        assert_eq!(
            resolved(6, &row.repeat(4)),
            [255, 255, 0, 0, 0, 0].repeat(4)
        );
    }

    #[test]
    fn backdrops_can_leak_between_shapes() {
        let (a, b, white) = ([200, 0, 0, 255], [0, 0, 200, 255], [255; 4]);
        let (a, b, white) = (blend(a), blend(b), blend(white));
        for s in [0.1f32, 0.4, 0.5, 0.8] {
            let c =
                std::array::from_fn(|i| b[i] * (1.0 - s) + a[i] * s * s + white[i] * s * (1.0 - s));
            let (found, gap) = leaking(&c, &a, &b, &white);
            assert!(
                (found - s).abs() < 1e-3 && gap < 1e-3,
                "{s}: {found}, {gap}"
            );
        }
    }

    #[test]
    fn narrow_corners_are_not_a_new_color() {
        // Il vano si stringe verso il basso, lontano da ogni zona piatta chiara.
        let mut pixels = Vec::new();
        for gap in [
            3.0, 3.0, 3.0, 2.3, 1.8, 1.4, 1.1, 0.8, 0.5, 0.2, 0.0, 0.0f64,
        ] {
            for x in 0..9 {
                let light = (3.3 + gap).min(f64::from(x) + 1.0) - 3.3f64.max(f64::from(x));
                pixels.push((255.0 * light.clamp(0.0, 1.0)).round() as u8);
            }
        }
        assert!(resolved(9, &pixels).iter().all(|&v| v == 0 || v == 255));
    }

    #[test]
    fn thin_lines_survive() {
        // Una linea nera di un pixel a cavallo di due colonne, poi centrata.
        let pixels: Vec<u8> = [[255, 255, 140, 115, 255, 255]; 3]
            .into_iter()
            .chain([[255, 255, 255, 0, 255, 255]; 3])
            .flatten()
            .collect();
        let out = resolved(6, &pixels);
        for row in out.chunks(6) {
            assert_eq!(row[3], 0, "{out:?}");
            assert_eq!([row[0], row[1], row[4], row[5]], [255; 4]);
        }
    }

    #[test]
    fn crisp_images_do_not_change() {
        // Una linea grigia di un pixel accanto a un quadrato bianco, su nero.
        let pixels: Vec<u8> = (0..64)
            .map(|i| match (i % 8, i / 8) {
                (2, 1..7) => 90,
                (4..7, 2..6) => 255,
                _ => 0,
            })
            .collect();
        assert_eq!(resolved(8, &pixels), pixels);
    }
}
