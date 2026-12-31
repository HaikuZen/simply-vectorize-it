//! Stima della palette e assegnazione di ogni pixel a un colore.

use crate::RgbaImage;
use crate::color::{Perceptual, distance_sq, perceptual};

/// Due colori più vicini di così, in OKLab, sono considerati lo stesso.
const SAME_COLOR: f32 = 0.025;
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

struct Entry {
    key: u32,
    count: u64,
    color: Perceptual,
}

pub fn build(image: &RgbaImage, colors: Option<u16>) -> Indexed {
    let mut keys: Vec<u32> = image
        .pixels()
        .as_chunks::<4>()
        .0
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
    let mut threshold = SAME_COLOR;
    let mut leaders = loop {
        match find_leaders(&entries, &order, threshold) {
            Some(leaders) => break leaders,
            None => threshold *= 1.3,
        }
    };
    if let Some(colors) = colors {
        reduce(&entries, &mut leaders, usize::from(colors).max(1));
    }

    let assigned: Vec<u16> = entries
        .iter()
        .map(|e| nearest(&entries, &leaders, &e.color).0 as u16)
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
    let pixels = keys
        .iter()
        .map(|key| {
            entries
                .binary_search_by_key(key, |e| e.key)
                .map_or(0, |i| assigned[i])
        })
        .collect();
    Indexed { palette, pixels }
}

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
    use crate::Limits;

    fn image(colors: &[[u8; 4]]) -> RgbaImage {
        let data = colors.iter().flatten().copied().collect();
        RgbaImage::new(colors.len() as u32, 1, data, &Limits::default()).unwrap()
    }

    #[test]
    fn flat_colors_are_exact() {
        let (a, b, c) = ([233, 237, 242, 255], [211, 219, 230, 255], [9, 9, 9, 0]);
        let out = build(&image(&[a, a, b, a, b, c, [80, 0, 0, 0]]), None);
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
        assert!(build(&image(&ramp), None).palette.len() > 10);
        assert_eq!(build(&image(&ramp), Some(4)).palette.len(), 4);
    }

    #[test]
    fn many_distinct_colors_stay_bounded() {
        let noise: Vec<_> = (0..200_000u32)
            .map(|i| {
                let [r, g, b, _] = i.wrapping_mul(2_654_435_761).to_be_bytes();
                [r, g, b, 255]
            })
            .collect();
        let limits = Limits::default();
        let data = noise.iter().flatten().copied().collect();
        let image = RgbaImage::new(500, 400, data, &limits).unwrap();
        assert!(build(&image, None).palette.len() <= MAX_COLORS);
    }
}
