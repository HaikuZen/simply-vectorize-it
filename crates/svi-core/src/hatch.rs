//! Tratteggio fitto: tratti così vicini che la foto li confonde.
//!
//! Con due o tre pixel da un tratto all'altro la griglia dei pixel non basta a
//! disegnarne i bordi, e la carta tra i tratti non torna mai bianca. Si lavora
//! quindi a dimensione doppia e, dove il tratteggio è fitto, la soglia tra carta e
//! inchiostro è quella che conserva il tono della zona.

/// Lato dei blocchi, in pixel della foto.
const BLOCK: usize = 6;
/// Una fessura è più chiara di ciò che ha da entrambe le parti almeno di tanto.
const GAP: f32 = 0.08;
/// In un disegno a tratteggio ne basta meno: dove è più scuro le fessure si
/// chiudono quasi.
const FAINT_GAP: f32 = 0.04;
/// Quota di fessure in un blocco fitto e nei suoi vicini.
const CROWDED: f32 = 0.25;
/// Quota minima di blocchi fitti: un disegno semplice non ne ha.
const MIN_CROWDED: f32 = 0.02;
/// Oltre, l'immagine doppia occuperebbe troppa memoria.
const MAX_PIXELS: usize = 4 << 20;

/// Coperture più basse sono grana della carta.
const GRAIN: f32 = 0.08;
/// Inchiostro in più rispetto alla copertura media, dove la zona è chiara: i
/// tratti più sbiaditi si perdono con la grana.
const FADED: f32 = 0.04;
const LIMITS: [f32; 2] = [0.2, 0.8];
const BINS: usize = 64;

/// Zone fitte di una foto, su una griglia di blocchi.
#[derive(Clone)]
pub struct Crowded {
    side: usize,
    columns: usize,
    rows: usize,
    blocks: Vec<bool>,
}

impl Crowded {
    /// `light` è la luminosità, tra 0 e 1. `None` se il tratteggio fitto è troppo
    /// poco per contare.
    pub fn find(light: &[f32], width: usize, height: usize) -> Option<Self> {
        const REACH: usize = 3;
        if light.len() > MAX_PIXELS || width.min(height) <= 2 * REACH {
            return None;
        }
        let (columns, rows) = (width.div_ceil(BLOCK), height.div_ceil(BLOCK));
        let mut counts = vec![[0u32; 3]; columns * rows];
        let w = width;
        let steps = [2, 3, 2 * w, 3 * w, 2 * (w + 1), 2 * (w - 1)];
        for y in REACH..height - REACH {
            for x in REACH..width - REACH {
                let i = y * w + x;
                let gap = |step: usize| light[i] - light[i - step].max(light[i + step]);
                let gap = steps.into_iter().map(gap).fold(0.0, f32::max);
                let [clear, faint, all] = &mut counts[y / BLOCK * columns + x / BLOCK];
                *clear += u32::from(gap > GAP);
                *faint += u32::from(gap > FAINT_GAP);
                *all += 1;
            }
        }
        let crowded = |kind: usize| {
            let counts = &counts;
            (0..columns * rows).map(move |b| {
                let (mut gaps, mut all) = (0, 0);
                for near in around(b, columns, rows) {
                    gaps += counts[near][kind];
                    all += counts[near][2];
                }
                all > 0 && gaps as f32 >= CROWDED * all as f32
            })
        };
        let found = crowded(0).filter(|&b| b).count();
        (found as f32 >= MIN_CROWDED * (columns * rows) as f32).then(|| Self {
            side: BLOCK,
            columns,
            rows,
            blocks: crowded(1).collect(),
        })
    }

    /// Dice se un pixel sta in una zona fitta.
    pub fn at(&self, x: usize, y: usize) -> bool {
        self.blocks[y / self.side * self.columns + x / self.side]
    }

    /// Le stesse zone sull'immagine doppia.
    pub fn doubled(mut self) -> Self {
        self.side *= 2;
        self
    }

    /// Soglie che conservano il tono. `share` è la copertura di un pixel, se sta
    /// tra la carta e un inchiostro.
    pub fn limits(&self, width: usize, share: &[Option<f32>]) -> Limits<'_> {
        let mut bins = vec![[0u32; BINS]; self.blocks.len()];
        let mut sums = vec![[0.0f32; 2]; self.blocks.len()];
        for (i, share) in share.iter().enumerate() {
            let Some(share) = *share else { continue };
            let block = i / width / self.side * self.columns + i % width / self.side;
            let share = if share < GRAIN { 0.0 } else { share.min(1.0) };
            bins[block][(share * (BINS - 1) as f32) as usize] += 1;
            sums[block][0] += share;
            sums[block][1] += 1.0;
        }
        let limit = |b: usize| {
            if !self.blocks[b] {
                return None;
            }
            let mut near = [0u32; BINS];
            let (mut covered, mut all) = (0.0, 0.0);
            for j in around(b, self.columns, self.rows) {
                (0..BINS).for_each(|k| near[k] += bins[j][k]);
                covered += sums[j][0];
                all += sums[j][1];
            }
            // Pixel da inchiostrare, dal più coperto.
            let mut left = covered + FADED * (all - covered);
            for (k, &count) in near.iter().enumerate().rev() {
                let count = count as f32;
                if left <= count && count > 0.0 {
                    let limit = (k as f32 + 1.0 - left / count) / (BINS - 1) as f32;
                    return Some(limit.clamp(LIMITS[0], LIMITS[1]));
                }
                left -= count;
            }
            None
        };
        Limits {
            crowded: self,
            width,
            values: (0..self.blocks.len()).map(limit).collect(),
        }
    }
}

/// Blocco e i suoi vicini.
fn around(b: usize, columns: usize, rows: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (b % columns, b / columns);
    let across = x.saturating_sub(1)..(x + 2).min(columns);
    (y.saturating_sub(1)..(y + 2).min(rows))
        .flat_map(move |y| across.clone().map(move |x| y * columns + x))
}

/// Copertura da cui un pixel prende l'inchiostro, nelle zone fitte.
pub struct Limits<'a> {
    crowded: &'a Crowded,
    width: usize,
    values: Vec<Option<f32>>,
}

impl Limits<'_> {
    /// Soglia in un pixel, graduale tra un blocco e l'altro; `None` fuori dalle
    /// zone fitte.
    pub fn at(&self, i: usize) -> Option<f32> {
        let Crowded {
            side,
            columns,
            rows,
            ..
        } = *self.crowded;
        let (x, y) = (i % self.width, i / self.width);
        self.values[y / side * columns + x / side]?;
        let place = |v: usize, count: usize| {
            let at = ((v as f32 + 0.5) / side as f32 - 0.5).max(0.0);
            let low = at as usize;
            let t = at - low as f32;
            [(low, 1.0 - t), ((low + 1).min(count - 1), t)]
        };
        let (mut sum, mut all) = (0.0, 0.0);
        for (row, down) in place(y, rows) {
            for (column, across) in place(x, columns) {
                if let Some(limit) = self.values[row * columns + column] {
                    sum += limit * down * across;
                    all += down * across;
                }
            }
        }
        (all > 0.0).then_some(sum / all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 120;
    const HEIGHT: usize = 90;

    /// Un reticolo ogni `step` pixel nella metà sinistra.
    fn light(step: usize) -> Vec<f32> {
        (0..WIDTH * HEIGHT)
            .map(|i| {
                let (x, y) = (i % WIDTH, i / WIDTH);
                let line = x % step == 0 || y % step == 0;
                if x < WIDTH / 2 && line { 0.3 } else { 1.0 }
            })
            .collect()
    }

    #[test]
    fn only_close_strokes_are_crowded() {
        let crowded = Crowded::find(&light(4), WIDTH, HEIGHT).unwrap();
        let row = crowded.columns * (crowded.rows / 2);
        assert!(crowded.blocks[row + 4]);
        assert!(!crowded.blocks[row + crowded.columns - 2]);
        assert!(Crowded::find(&light(15), WIDTH, HEIGHT).is_none());
        assert!(Crowded::find(&[1.0; 36], 6, 6).is_none());
    }

    #[test]
    fn limits_keep_the_tone() {
        let crowded = Crowded::find(&light(4), WIDTH, HEIGHT).unwrap();
        // Coperture sfocate: un quarto dei pixel vale 0,7, gli altri 0,2.
        let share: Vec<_> = (0..WIDTH * HEIGHT)
            .map(|i| Some(if i % 4 == 0 { 0.7 } else { 0.2 }))
            .collect();
        let limits = crowded.limits(WIDTH, &share);
        let middle = HEIGHT / 2 * WIDTH + WIDTH / 4;
        let limit = limits.at(middle).unwrap();
        assert!((0.2..0.7).contains(&limit), "{limit}");
        assert!(limits.at(middle + WIDTH / 2).is_none());
    }
}
