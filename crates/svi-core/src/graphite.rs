//! Tratti a matita: la grafite salta i punti bassi della carta, e un tratto intero
//! diventa una fila di macchie più o meno scure.
//!
//! Lungo il tratto il tono cambia di continuo, attraverso no: se ne fa la media
//! nella direzione del tratto, che lo ricuce senza allargarlo. La stessa grana dice
//! se il disegno è a matita: un tratto a penna è scuro uguale lungo tutta la retta.

/// Direzioni provate, su mezzo giro, e punti per parte.
const TURNS: usize = 16;
const REACH: usize = 3;
const POINTS: usize = 2 * REACH + 1;
/// Toni più chiari, anche lungo un tratto, sono grana della carta.
const BLANK: f32 = 0.05;
/// Peso del pezzo più chiaro nella media: tra due tratti vicini una retta obliqua ne
/// tocca uno per parte, e senza di lui li unirebbe.
const WEAKEST: f32 = 0.5;

/// Il mezzo di un tratto è scuro almeno tanto, e a `BESIDE` pixel di lato il tono
/// scende sotto questa parte.
const MARKED: f32 = 0.1;
const BESIDE: f32 = 2.5;
const FALL: f32 = 0.6;
/// Tra i punti in cui il tratto prosegue da tutte e due le parti (`GOES_ON`), quelli
/// in cui i due pezzi sono scuri uguale (`EVEN`): a penna sono almeno il 60%, a matita
/// al massimo il 41%.
const GOES_ON: f32 = 0.7;
const EVEN: f32 = 0.9;
const MAX_EVEN: f32 = 0.5;
/// Punti che servono per giudicare.
const MIN_MIDDLES: usize = 200;
/// Quota dei tratti meno scuri del segno pieno.
const FULL: f32 = 0.9;

/// Lato, in pixel, a cui si riduce circa una foto grande.
const SIDE: usize = 1000;
/// Lato dei blocchi con cui si salta la carta vuota: più di `REACH`.
const BLOCK: usize = 8;

/// Spostamenti lungo una direzione.
type Line = [(f32, f32); POINTS];

fn lines() -> [Line; TURNS] {
    std::array::from_fn(|turn| {
        let angle = turn as f32 * std::f32::consts::PI / TURNS as f32;
        // `sin` e `cos` non danno gli stessi bit ovunque: qui basta un centesimo.
        let round = |v: f32| (v * 256.0).round() / 256.0;
        let (x, y) = (round(angle.cos()), round(angle.sin()));
        std::array::from_fn(|k| {
            let t = k as f32 - REACH as f32;
            (x * t, y * t)
        })
    })
}

/// Tono di ogni pixel, da 0 (carta) a 1.
struct Tones<'a> {
    dark: &'a [f32],
    width: usize,
    height: usize,
}

/// Tono lungo la retta migliore per un pixel.
#[derive(Clone, Copy, Default)]
struct Along {
    mean: f32,
    /// Media che tiene conto del pezzo più chiaro.
    joined: f32,
    turn: usize,
}

impl Tones<'_> {
    /// Tono in un punto tra i pixel.
    fn at(&self, x: f32, y: f32) -> f32 {
        let (left, top) = (x.floor(), y.floor());
        let (tx, ty) = (x - left, y - top);
        let pixel = |dx: isize, dy: isize| {
            let x = (left as isize + dx).clamp(0, self.width as isize - 1) as usize;
            let y = (top as isize + dy).clamp(0, self.height as isize - 1) as usize;
            self.dark[y * self.width + x]
        };
        (pixel(0, 0) * (1.0 - tx) + pixel(1, 0) * tx) * (1.0 - ty)
            + (pixel(0, 1) * (1.0 - tx) + pixel(1, 1) * tx) * ty
    }

    fn read(&self, x: f32, y: f32, line: &Line) -> [f32; POINTS] {
        line.map(|(dx, dy)| self.at(x + dx, y + dy))
    }

    fn along(&self, x: f32, y: f32, lines: &[Line]) -> Along {
        let mut best = Along::default();
        for (turn, line) in lines.iter().enumerate() {
            let tones = self.read(x, y, line);
            let mean = average(&tones);
            let [before, here, after] = thirds(&tones);
            let weakest = here.min(before.max(after));
            best.joined = best.joined.max(mean * (1.0 - WEAKEST) + weakest * WEAKEST);
            if mean > best.mean {
                (best.mean, best.turn) = (mean, turn);
            }
        }
        best
    }

    /// Se il pixel sta in mezzo a un tratto lungo `line`, i toni dei due pezzi.
    fn middle(&self, x: f32, y: f32, line: &Line, mean: f32) -> Option<[f32; 2]> {
        let (dx, dy) = line[REACH + 1];
        let beside = |t: f32| average(&self.read(x - dy * t, y + dx * t, line));
        let inside = mean >= MARKED
            && beside(1.0).max(beside(-1.0)) <= mean
            && beside(BESIDE).max(beside(-BESIDE)) <= FALL * mean;
        let [before, _, after] = thirds(&self.read(x, y, line));
        inside.then_some([before.min(after), before.max(after)])
    }

    /// Blocchi che, con quelli attorno, non hanno che carta.
    fn blank(&self) -> Vec<bool> {
        let (across, down) = (self.width.div_ceil(BLOCK), self.height.div_ceil(BLOCK));
        let mut most = vec![0.0f32; across * down];
        for (i, &dark) in self.dark.iter().enumerate() {
            let most = &mut most[i / self.width / BLOCK * across + i % self.width / BLOCK];
            *most = most.max(dark);
        }
        (0..most.len())
            .map(|b| {
                let (x, y) = (b % across, b / across);
                let rows = y.saturating_sub(1)..(y + 2).min(down);
                let columns = x.saturating_sub(1)..(x + 2).min(across);
                rows.into_iter().all(|y| {
                    let row = &most[y * across..][columns.clone()];
                    row.iter().all(|&most| most < BLANK)
                })
            })
            .collect()
    }
}

fn average(tones: &[f32]) -> f32 {
    tones.iter().sum::<f32>() / tones.len() as f32
}

/// Media dei pezzi prima, attorno e dopo il centro.
fn thirds(tones: &[f32; POINTS]) -> [f32; 3] {
    [0, 2, 4].map(|k| average(&tones[k..k + 3]))
}

/// Copertura di ogni pixel, ricucita lungo i tratti, in un disegno a matita. `dark` è
/// quanto ogni pixel è più scuro della carta, da 0 a 1. `None` se i tratti sono
/// uniformi, come quelli a penna.
///
/// In una foto grande tratti e grana occupano più pixel: si cercano a lati
/// ridotti, e il secondo valore dice di quante volte.
pub fn strokes(dark: &[f32], width: usize) -> Option<(Vec<f32>, usize)> {
    let height = dark.len() / width;
    let times = (width.max(height) + SIDE / 2) / SIDE;
    if times <= 1 {
        return Some((joined(dark, width)?, 1));
    }
    let (across, down) = (width.div_ceil(times), height.div_ceil(times));
    let mut small = vec![(0.0f32, 0u32); across * down];
    for (i, &dark) in dark.iter().enumerate() {
        let (sum, count) = &mut small[i / width / times * across + i % width / times];
        *sum += dark;
        *count += 1;
    }
    let small: Vec<f32> = small.iter().map(|&(s, n)| s / n as f32).collect();
    let share = joined(&small, across)?;
    let tones = Tones {
        dark: &share,
        width: across,
        height: down,
    };
    let place = |at: usize| (at as f32 + 0.5) / times as f32 - 0.5;
    let whole = (0..dark.len()).map(|i| tones.at(place(i % width), place(i / width)));
    Some((whole.collect(), times))
}

/// Come [`strokes`], con tratti larghi pochi pixel.
fn joined(dark: &[f32], width: usize) -> Option<Vec<f32>> {
    let lines = lines();
    let tones = Tones {
        dark,
        width,
        height: dark.len() / width,
    };
    let blank = tones.blank();
    let across = width.div_ceil(BLOCK);
    let mut depths = Vec::new();
    let (mut going, mut even) = (0usize, 0usize);
    let mut joined = Vec::with_capacity(dark.len());
    for (i, &own) in dark.iter().enumerate() {
        if blank[i / width / BLOCK * across + i % width / BLOCK] {
            joined.push(own);
            continue;
        }
        let (x, y) = ((i % width) as f32, (i / width) as f32);
        let along = tones.along(x, y, &lines);
        joined.push(if along.mean < BLANK {
            own
        } else {
            along.joined
        });
        let Some([less, more]) = tones.middle(x, y, &lines[along.turn], along.mean) else {
            continue;
        };
        depths.push(along.joined);
        going += usize::from(less >= GOES_ON * more);
        even += usize::from(less >= EVEN * more);
    }
    if going < MIN_MIDDLES || even as f32 > MAX_EVEN * going as f32 {
        return None;
    }
    let at = (depths.len() as f32 * FULL) as usize;
    let full = *depths.select_nth_unstable_by(at, f32::total_cmp).1;
    joined.iter_mut().for_each(|tone| *tone /= full);
    Some(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 96;

    /// Righe oblique larghe due pixel; `tone` dà quanto è scura ognuna, punto per punto.
    fn sheet(tone: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut dark = vec![0.0; W * W];
        for start in (8..80).step_by(12) {
            for x in 8..88 {
                let y = start + x / 8;
                dark[y * W + x] = tone(x);
                dark[(y + 1) * W + x] = tone(x);
            }
        }
        dark
    }

    /// La grana: un punto chiaro ogni tre.
    fn grainy(x: usize) -> f32 {
        if x.is_multiple_of(3) {
            0.1
        } else {
            0.5 + 0.02 * (x * 7 % 11) as f32
        }
    }

    #[test]
    fn grain_breaks_are_closed_along_the_stroke() {
        // Chiaro e scuro a tratti lunghi: i due pezzi attorno a un punto differiscono.
        let dark = sheet(|x| grainy(x) * if x / 4 % 2 == 0 { 1.0 } else { 0.7 });
        let (share, _) = strokes(&dark, W).unwrap();
        for x in 16..80 {
            let y = 32 + x / 8;
            let stroke = share[y * W + x].max(share[(y + 1) * W + x]);
            assert!(stroke > 0.5, "interrotto a {x}: {stroke}");
            assert!(share[(y + 5) * W + x] < 0.2, "allargato a {x}");
        }
    }

    #[test]
    fn large_photos_are_searched_at_a_smaller_size() {
        let dark = sheet(|x| grainy(x) * if x / 4 % 2 == 0 { 1.0 } else { 0.7 });
        // Lo stesso foglio tre volte più grande, in una foto di lato maggiore.
        let (times, side) = (3, 3 * SIDE);
        let mut large = vec![0.0; side * W * times];
        for (i, tone) in large.iter_mut().enumerate() {
            let (x, y) = (i % side / times, i / side / times);
            if x < W {
                *tone = dark[y * W + x];
            }
        }
        let (small, _) = strokes(&dark, W).unwrap();
        let (share, scale) = strokes(&large, side).unwrap();
        assert_eq!(scale, times);
        assert_eq!(share.len(), large.len());
        // Al centro di ogni quadrato il valore è quello del foglio piccolo.
        for (i, &expected) in small.iter().enumerate() {
            let (x, y) = (i % W, i / W);
            // Vicino al tono della carta decide un arrotondamento.
            if x + 8 < W && expected > 0.2 {
                let found = share[(y * times + 1) * side + x * times + 1];
                assert!(
                    (found - expected).abs() < 0.02,
                    "{x} {y}: {found} {expected}"
                );
            }
        }
    }

    #[test]
    fn even_strokes_are_not_pencil() {
        assert!(strokes(&sheet(|_| 0.9), W).is_none());
        assert!(strokes(&sheet(|_| 0.3), W).is_none());
    }

    #[test]
    fn empty_or_tiny_sheets_are_not_pencil() {
        assert!(strokes(&vec![0.0; W * W], W).is_none());
        assert!(strokes(&vec![0.04; W * W], W).is_none());
        assert!(strokes(&[0.5], 1).is_none());
        assert!(strokes(&[0.5, 0.0, 0.7], 3).is_none());
    }
}
