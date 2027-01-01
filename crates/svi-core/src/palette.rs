//! Stima della palette e assegnazione di ogni pixel a un colore.

use crate::color::{Perceptual, distance_sq, perceptual};

/// Due colori più vicini di così, in OKLab, sono considerati lo stesso.
pub const SAME_COLOR: f32 = 0.025;
/// Numero massimo di colori quando non è l'utente a fissarlo.
const MAX_COLORS: usize = 256;
/// Oltre questo numero di colori distinti si scartano i bit meno significativi,
/// per limitare il costo sulle fotografie e sul rumore.
const MAX_DISTINCT: usize = 1 << 16;

pub struct Indexed {
    pub palette: Vec<[u8; 4]>,
    /// Indice nella palette di ogni pixel.
    pub pixels: Vec<u16>,
}

impl Indexed {
    /// Indice di un colore, aggiunto se manca.
    pub fn add(&mut self, color: [u8; 4]) -> u16 {
        let known = self.palette.iter().position(|&c| c == color);
        known.unwrap_or_else(|| {
            self.palette.push(color);
            self.palette.len() - 1
        }) as u16
    }

    /// Toglie dalla palette i colori che nessun pixel usa.
    pub fn compact(&mut self) {
        let mut used = vec![false; self.palette.len()];
        for &pixel in &self.pixels {
            used[usize::from(pixel)] = true;
        }
        let mut next = 0;
        let names: Vec<u16> = used
            .iter()
            .map(|&used| {
                next += u16::from(used);
                next.saturating_sub(1)
            })
            .collect();
        for pixel in &mut self.pixels {
            *pixel = names[usize::from(*pixel)];
        }
        let mut used = used.into_iter();
        self.palette.retain(|_| used.next() == Some(true));
    }
}

struct Entry {
    key: u32,
    count: u64,
    color: Perceptual,
}

pub fn build(pixels: &[[u8; 4]], colors: Option<u16>, same: f32) -> Indexed {
    Tally::new(pixels).build(colors, same)
}

/// Colori distinti di un'immagine, da cui ricavare una o più palette.
pub struct Tally {
    entries: Vec<Entry>,
    /// Dai più frequenti.
    order: Vec<usize>,
    /// Posizione in `entries` del colore di ogni pixel.
    pixels: Vec<u32>,
}

impl Tally {
    pub fn new(pixels: &[[u8; 4]]) -> Self {
        let mut keys: Vec<u32> = pixels
            .iter()
            // Il colore di un pixel invisibile non conta.
            .map(|p| if p[3] == 0 { 0 } else { u32::from_be_bytes(*p) })
            .collect();
        let mut entries = histogram(&keys);
        for bits in 1..8 {
            if entries.len() <= MAX_DISTINCT {
                break;
            }
            for key in &mut keys {
                *key = coarse(*key, bits);
            }
            entries = histogram(&keys);
        }

        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by_key(|&i| (std::cmp::Reverse(entries[i].count), entries[i].key));
        // Pixel vicini hanno spesso lo stesso colore.
        let mut last = (entries.first().map_or(0, |e| e.key), 0);
        let pixels = keys
            .iter()
            .map(|&key| {
                if key != last.0 {
                    let found = entries.binary_search_by_key(&key, |e| e.key);
                    last = (key, found.map_or(0, |i| i as u32));
                }
                last.1
            })
            .collect();
        Self {
            entries,
            order,
            pixels,
        }
    }

    /// Palette con al massimo `colors` colori, o con quelli che distano almeno `same`.
    pub fn build(&self, colors: Option<u16>, same: f32) -> Indexed {
        let entries = &self.entries;
        let mut threshold = same;
        let mut leaders = loop {
            match find_leaders(entries, &self.order, threshold) {
                Some(leaders) => break leaders,
                None => threshold *= 1.1,
            }
        };
        if let Some(colors) = colors {
            reduce(entries, &mut leaders, usize::from(colors).max(1));
        }

        let assigned: Vec<u16> = entries
            .iter()
            .map(|e| nearest(entries, &leaders, &e.color).0 as u16)
            .collect();
        let palette = (0..leaders.len())
            .map(|i| {
                let members = entries
                    .iter()
                    .zip(&assigned)
                    .filter(|(_, a)| usize::from(**a) == i)
                    .map(|(e, _)| e);
                representative(&entries[leaders[i]], members)
            })
            .collect();
        let pixels = self.pixels.iter().map(|&i| assigned[i as usize]).collect();
        Indexed { palette, pixels }
    }
}

/// Ricalcola la palette dai pixel originali. In un JPEG le zone lontane dai
/// bordi conservano il colore di partenza: se uno domina lo si usa così com'è,
/// altrimenti si prende la media. `solid` esclude i pixel di bordo.
pub fn repaint(indexed: &mut Indexed, raw: &[[u8; 4]], solid: impl Fn(usize) -> bool) {
    typical(&indexed.pixels, raw, solid, |i, c| {
        indexed.palette[usize::from(i)] = c
    });
}

/// Sostituisce a ogni pixel il colore tipico della sua regione. Una regione
/// fatta solo di pixel di bordo usa quelli.
pub fn flatten(labels: &[u32], raw: &[[u8; 4]], solid: impl Fn(usize) -> bool) -> Vec<[u8; 4]> {
    let count = labels.iter().max().map_or(0, |&l| l as usize + 1);
    let mut colors = vec![[0; 4]; count];
    typical(labels, raw, |_| true, |i, c| colors[i as usize] = c);
    typical(labels, raw, solid, |i, c| colors[i as usize] = c);
    labels.iter().map(|&l| colors[l as usize]).collect()
}

fn typical<T: Copy + Into<u32>>(
    labels: &[T],
    raw: &[[u8; 4]],
    solid: impl Fn(usize) -> bool,
    mut set: impl FnMut(T, [u8; 4]),
) {
    // Prima si raccolgono i pixel di ogni gruppo, poi si ordinano i suoi colori.
    let index = |label: T| label.into() as usize;
    let mut ends: Vec<usize> = Vec::new();
    for (_, &label) in labels.iter().enumerate().filter(|&(i, _)| solid(i)) {
        if index(label) >= ends.len() {
            ends.resize(index(label) + 1, 0);
        }
        ends[index(label)] += 1;
    }
    let mut total = 0;
    for end in &mut ends {
        // Per ora è la posizione del primo pixel del gruppo.
        total += std::mem::replace(end, total);
    }
    let mut members = vec![0u32; total];
    let mut names: Vec<Option<T>> = vec![None; ends.len()];
    for (i, &label) in labels.iter().enumerate().filter(|&(i, _)| solid(i)) {
        let next = &mut ends[index(label)];
        members[*next] = u32::from_be_bytes(raw[i]);
        *next += 1;
        names[index(label)] = Some(label);
    }
    let mut start = 0;
    for (name, end) in names.into_iter().zip(ends) {
        let group = &mut members[start..end];
        start = end;
        let Some(name) = name else {
            continue;
        };
        group.sort_unstable();
        let (mut mode, mut sum) = ((0, 0), [0u64; 4]);
        for run in group.chunk_by(|a, b| a == b) {
            mode = mode.max((run.len(), run[0]));
            for (sum, c) in sum.iter_mut().zip(run[0].to_be_bytes()) {
                *sum += u64::from(c) * run.len() as u64;
            }
        }
        let total = group.len() as u64;
        let color = if mode.0 as u64 * DOMINANT >= total {
            mode.1.to_be_bytes()
        } else {
            sum.map(|s| ((s + total / 2) / total) as u8)
        };
        set(name, color);
    }
}

/// Un colore domina se copre almeno un pixel su tanti.
const DOMINANT: u64 = 8;

/// Colori distinti, in ordine di chiave.
fn histogram(keys: &[u32]) -> Vec<Entry> {
    let mut sorted = keys.to_vec();
    sorted.sort_unstable();
    sorted
        .chunk_by(|a, b| a == b)
        .map(|run| Entry {
            key: run[0],
            count: run.len() as u64,
            color: perceptual(run[0].to_be_bytes()),
        })
        .collect()
}

/// Azzera i bit bassi e sostituisce il valore centrale dell'intervallo.
/// Trasparenza e opacità complete restano tali.
fn coarse(key: u32, bits: u32) -> u32 {
    if key == 0 {
        return 0;
    }
    let mask = !0u8 << bits;
    let [r, g, b, a] = key.to_be_bytes();
    let round = |c: u8| (c & mask) | (1 << (bits - 1));
    let alpha = if a == 255 { 255 } else { round(a) };
    u32::from_be_bytes([round(r), round(g), round(b), alpha])
}

/// Sceglie i colori più frequenti che distano tra loro almeno `threshold`.
/// `None` se sono troppi.
fn find_leaders(entries: &[Entry], order: &[usize], threshold: f32) -> Option<Vec<usize>> {
    let mut leaders: Vec<usize> = Vec::new();
    for &i in order {
        let color = &entries[i].color;
        let limit = threshold * threshold;
        if leaders
            .iter()
            .all(|&l| distance_sq(&entries[l].color, color) >= limit)
        {
            if leaders.len() == MAX_COLORS {
                return None;
            }
            leaders.push(i);
        }
    }
    Some(leaders)
}

fn nearest(entries: &[Entry], leaders: &[usize], color: &Perceptual) -> (usize, f32) {
    let mut best = (0, f32::INFINITY);
    for (i, &leader) in leaders.iter().enumerate() {
        let d = distance_sq(&entries[leader].color, color);
        if d < best.1 {
            best = (i, d);
        }
    }
    best
}

/// Elimina un colore alla volta: quello la cui scomparsa sposta di meno
/// l'immagine, cioè con il minor prodotto tra pixel e distanza al quadrato.
fn reduce(entries: &[Entry], leaders: &mut Vec<usize>, target: usize) {
    let mut weight = vec![0u64; leaders.len()];
    for e in entries {
        weight[nearest(entries, leaders, &e.color).0] += e.count;
    }
    while leaders.len() > target {
        let mut best = (0, 0, f64::INFINITY);
        for (i, &leader) in leaders.iter().enumerate() {
            for (j, &other) in leaders.iter().enumerate() {
                let d = distance_sq(&entries[leader].color, &entries[other].color);
                let cost = f64::from(d) * weight[i] as f64;
                if i != j && cost < best.2 {
                    best = (i, j, cost);
                }
            }
        }
        weight[best.1] += weight[best.0];
        leaders.remove(best.0);
        weight.remove(best.0);
    }
}

/// Se un colore domina il gruppo lo si usa così com'è: nella grafica piatta è
/// quello scelto da chi ha disegnato. Altrimenti si usa la media.
fn representative<'a>(leader: &Entry, members: impl Iterator<Item = &'a Entry>) -> [u8; 4] {
    let mut total = 0;
    let mut sum = [0u64; 4];
    for e in members {
        let c = e.key.to_be_bytes();
        total += e.count;
        for (sum, c) in sum.iter_mut().zip(c) {
            *sum += u64::from(c) * e.count;
        }
    }
    if leader.count * 2 >= total || leader.key == 0 {
        return leader.key.to_be_bytes();
    }
    sum.map(|s| ((s + total / 2) / total) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_colors_are_dropped() {
        let gray = |v| [v, v, v, 255];
        let mut indexed = Indexed {
            palette: [0, 1, 2, 3].map(gray).to_vec(),
            pixels: vec![3, 1, 3],
        };
        indexed.compact();
        assert_eq!(indexed.palette, [gray(1), gray(3)]);
        assert_eq!(indexed.pixels, [1, 0, 1]);
        assert_eq!((indexed.add(gray(3)), indexed.add(gray(7))), (1, 2));
    }

    #[test]
    fn flat_colors_are_exact() {
        let (a, b, c) = ([233, 237, 242, 255], [211, 219, 230, 255], [9, 9, 9, 0]);
        let out = build(&[a, a, b, a, b, c, [80, 0, 0, 0]], None, SAME_COLOR);
        let colors: Vec<_> = out
            .pixels
            .iter()
            .map(|&i| out.palette[usize::from(i)])
            .collect();
        assert_eq!(colors, [a, a, b, a, b, [0; 4], [0; 4]]);
    }

    #[test]
    fn color_count_can_be_fixed() {
        let ramp: Vec<_> = (0..=255).map(|v| [v, v, v, 255]).collect();
        assert!(build(&ramp, None, SAME_COLOR).palette.len() > 10);
        assert_eq!(build(&ramp, Some(4), SAME_COLOR).palette.len(), 4);
    }

    #[test]
    fn many_distinct_colors_stay_bounded() {
        let noise: Vec<_> = (0..200_000u32)
            .map(|i| {
                let [r, g, b, _] = i.wrapping_mul(2_654_435_761).to_be_bytes();
                [r, g, b, 255]
            })
            .collect();
        assert!(build(&noise, None, SAME_COLOR).palette.len() <= MAX_COLORS);
    }
}
