//! Fusione delle regioni che non giustificano il proprio contorno.
//!
//! Unire due regioni accorcia i confini ma sposta i colori. Si procede finché
//! l'errore aggiunto, rispetto al confine tolto, resta sotto una soglia: così
//! spariscono macchie e bande dovute al rumore, mentre restano i tratti
//! sottili ben contrastati. È il criterio di Mumford e Shah.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use crate::color::{even_darks, perceptual};
use crate::palette::Indexed;
use crate::regions::Regions;

struct Node {
    parent: u32,
    area: f64,
    sum: [f64; 4],
    /// Colore della parte più estesa.
    color: (u32, u16),
    /// Lunghezza del confine con ogni vicino; i nomi possono essere superati.
    borders: BTreeMap<u32, f64>,
}

/// Costo ordinabile: le frazioni servono solo a scegliere l'ordine.
fn key(cost: f64) -> u64 {
    (cost * 1e12).min(1e18) as u64
}

/// Restituisce, per ogni pixel, la regione in cui è finito.
///
/// `simplicity`, da 0 a 1, toglie più facilmente le regioni piccole.
pub fn merge(
    regions: &Regions,
    indexed: &mut Indexed,
    colors: &[[u8; 4]],
    limit: f64,
    simplicity: f64,
) -> Vec<u32> {
    let cost = |a: &Node, b: &Node, length| {
        let fixed = REGION + (SIMPLE_REGION - REGION) * simplicity;
        gap(a, b) / (length + fixed)
    };
    let mut nodes: Vec<Node> = (0..regions.areas.len())
        .map(|i| Node {
            parent: i as u32,
            area: 0.0,
            sum: [0.0; 4],
            color: (regions.areas[i], regions.colors[i]),
            borders: BTreeMap::new(),
        })
        .collect();
    let (labels, w) = (&regions.labels, regions.width);
    // Pixel vicini hanno spesso lo stesso colore.
    let even = |c| even_darks(perceptual(c)).map(f64::from);
    let mut last = ([0; 4], even([0; 4]));
    for (i, &label) in labels.iter().enumerate() {
        if colors[i] != last.0 {
            last = (colors[i], even(colors[i]));
        }
        let node = &mut nodes[label as usize];
        node.area += 1.0;
        for (sum, c) in node.sum.iter_mut().zip(last.1) {
            *sum += c;
        }
        let mut touch = |j: usize| {
            let other = labels[j];
            if other != label {
                *nodes[label as usize].borders.entry(other).or_default() += 1.0;
                *nodes[other as usize].borders.entry(label).or_default() += 1.0;
            }
        };
        if i % w > 0 {
            touch(i - 1);
        }
        if i >= w {
            touch(i - w);
        }
    }

    let mut queue = BinaryHeap::new();
    for (a, node) in nodes.iter().enumerate() {
        for (&b, &length) in node.borders.range(a as u32 + 1..) {
            let cost = cost(node, &nodes[b as usize], length);
            if cost < limit {
                queue.push(Reverse((key(cost), a as u32, b)));
            }
        }
    }
    while let Some(Reverse((expected, a, b))) = queue.pop() {
        let (a, b) = (find(&mut nodes, a), find(&mut nodes, b));
        if a == b {
            continue;
        }
        // Il vicino più grande assorbe l'altro.
        let (a, b) = if (nodes[a as usize].area, b) >= (nodes[b as usize].area, a) {
            (a, b)
        } else {
            (b, a)
        };
        let Some(&length) = nodes[b as usize].borders.get(&a) else {
            continue;
        };
        let now = cost(&nodes[a as usize], &nodes[b as usize], length);
        if now >= limit {
            continue;
        }
        if key(now) > expected {
            queue.push(Reverse((key(now), a, b)));
            continue;
        }
        let gone = std::mem::take(&mut nodes[b as usize].borders);
        let (area, sum, color) = {
            let b = &nodes[b as usize];
            (b.area, b.sum, b.color)
        };
        nodes[b as usize].parent = a;
        let target = &mut nodes[a as usize];
        target.area += area;
        target.sum.iter_mut().zip(sum).for_each(|(s, v)| *s += v);
        target.color = target.color.max(color);
        target.borders.remove(&b);
        for (c, length) in gone {
            if c == a {
                continue;
            }
            let total = {
                let total = nodes[a as usize].borders.entry(c).or_default();
                *total += length;
                *total
            };
            let borders = &mut nodes[c as usize].borders;
            borders.remove(&b);
            borders.insert(a, total);
            let cost = cost(&nodes[a as usize], &nodes[c as usize], total);
            if cost < limit {
                queue.push(Reverse((key(cost), a.min(c), a.max(c))));
            }
        }
    }
    indexed
        .pixels
        .iter_mut()
        .zip(labels)
        .map(|(pixel, &label)| {
            let root = find(&mut nodes, label);
            *pixel = nodes[root as usize].color.1;
            root
        })
        .collect()
}

/// Ogni regione costa quanto questa lunghezza di confine, anche se è minuscola:
/// i suoi nodi non scendono sotto un minimo.
const REGION: f64 = 25.0;
/// Lo stesso costo quando si semplifica.
const SIMPLE_REGION: f64 = 50.0;

/// Errore quadratico aggiunto dall'unione.
fn gap(a: &Node, b: &Node) -> f64 {
    let gap: f64 = (0..4)
        .map(|k| (a.sum[k] / a.area - b.sum[k] / b.area).powi(2))
        .sum();
    gap * a.area * b.area / (a.area + b.area)
}

fn find(nodes: &mut [Node], mut i: u32) -> u32 {
    while nodes[i as usize].parent != i {
        let parent = nodes[i as usize].parent;
        nodes[i as usize].parent = nodes[parent as usize].parent;
        i = parent;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions;

    #[test]
    fn faint_patches_merge_and_thin_strokes_survive() {
        // Su grigio: una macchia poco più chiara e una linea nera di un pixel.
        let color = |i: usize| match (i % 16, i / 16) {
            (2..6, 2..6) => 1,
            (10, _) => 2,
            _ => 0,
        };
        let palette = [[200, 200, 200, 255], [206, 206, 206, 255], [0, 0, 0, 255]];
        let mut indexed = Indexed {
            palette: palette.to_vec(),
            pixels: (0..256).map(color).collect(),
        };
        let colors: Vec<_> = (0..256).map(|i| palette[usize::from(color(i))]).collect();
        let regions = regions::segment(&mut indexed, 16, 16, 0);
        merge(&regions, &mut indexed, &colors, 0.03 * 0.03, 0.0);
        assert_eq!(indexed.pixels[3 * 16 + 3], 0);
        assert_eq!(indexed.pixels[3 * 16 + 10], 2);
    }
}
