//! Regioni connesse e fusione di quelle spurie.

use crate::color::{distance_sq, perceptual};
use crate::palette::Indexed;

/// Quale coppia di celle opposte è unita in un vertice in cui quattro celle si
/// toccano a scacchiera.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Saddle {
    None,
    /// In alto a sinistra con in basso a destra.
    Main,
    /// In alto a destra con in basso a sinistra.
    Anti,
}

pub struct Regions {
    pub width: usize,
    pub height: usize,
    /// Regione di ogni pixel, da 1. Lo zero indica l'esterno dell'immagine.
    pub labels: Vec<u32>,
    /// Indice nella palette di ogni regione; la posizione 0 non è usata.
    pub colors: Vec<u16>,
    pub areas: Vec<u32>,
    /// Vertici del reticolo, `(width + 1) × (height + 1)`.
    pub saddles: Vec<Saddle>,
}

struct Sets(Vec<u32>);

impl Sets {
    fn find(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            let parent = self.0[i as usize];
            self.0[i as usize] = self.0[parent as usize];
            i = parent;
        }
        i
    }

    fn union(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

pub fn segment(indexed: &mut Indexed, width: usize, height: usize, min_area: u32) -> Regions {
    loop {
        let regions = connect(&indexed.pixels, width, height);
        if !absorb_small(&regions, indexed, min_area) {
            return regions;
        }
    }
}

/// Le regioni sono connesse per lato. Dove quattro celle si toccano a
/// scacchiera si unisce anche in diagonale, altrimenti una linea sottile
/// obliqua si spezzerebbe; tra due coppie possibili vince quella che collega
/// il pezzo più piccolo, di solito il tratto e non lo sfondo.
fn connect(pixels: &[u16], w: usize, h: usize) -> Regions {
    let mut sets = Sets((0..pixels.len() as u32).collect());
    for i in 0..pixels.len() {
        if i % w > 0 && pixels[i] == pixels[i - 1] {
            sets.union(i as u32, i as u32 - 1);
        }
        if i >= w && pixels[i] == pixels[i - w] {
            sets.union(i as u32, (i - w) as u32);
        }
    }
    let mut size = vec![0u32; pixels.len()];
    for i in 0..pixels.len() {
        size[sets.find(i as u32) as usize] += 1;
    }
    let mut saddles = vec![Saddle::None; (w + 1) * (h + 1)];
    let mut joins = Vec::new();
    for y in 1..h {
        for x in 1..w {
            let d = y * w + x;
            let (a, b, c) = (d - w - 1, d - w, d - 1);
            let p = |i: usize| pixels[i];
            if p(a) == p(b) || p(a) == p(c) || p(d) == p(b) || p(d) == p(c) {
                continue;
            }
            let mut smallest = |i: usize, j: usize| {
                let (i, j) = (sets.find(i as u32), sets.find(j as u32));
                size[i as usize].min(size[j as usize])
            };
            let main = p(a) == p(d);
            let anti = p(b) == p(c);
            let saddle = match (main, anti) {
                (false, false) => continue,
                (true, false) => Saddle::Main,
                (false, true) => Saddle::Anti,
                (true, true) if smallest(a, d) <= smallest(b, c) => Saddle::Main,
                (true, true) => Saddle::Anti,
            };
            saddles[y * (w + 1) + x] = saddle;
            joins.push(if saddle == Saddle::Main {
                (a, d)
            } else {
                (b, c)
            });
        }
    }
    for (i, j) in joins {
        sets.union(i as u32, j as u32);
    }

    let mut names = vec![0u32; pixels.len()];
    let (mut colors, mut areas) = (vec![0], vec![0]);
    let labels = (0..pixels.len())
        .map(|i| {
            let root = sets.find(i as u32) as usize;
            if names[root] == 0 {
                names[root] = colors.len() as u32;
                colors.push(pixels[i]);
                areas.push(0);
            }
            areas[names[root] as usize] += 1;
            names[root]
        })
        .collect();
    Regions {
        width: w,
        height: h,
        labels,
        colors,
        areas,
        saddles,
    }
}

/// Ricolora le regioni piccole come il vicino più affine: molto confine in
/// comune e colore simile. Restituisce `false` se non c'è nulla da fare.
fn absorb_small(regions: &Regions, indexed: &mut Indexed, min_area: u32) -> bool {
    let small = |r: u32| regions.areas[r as usize] < min_area;
    let labels = &regions.labels;
    let mut borders: Vec<(u32, u32)> = Vec::new();
    for i in 0..labels.len() {
        let mut touch = |j: usize| {
            let (a, b) = (labels[i], labels[j]);
            if a != b {
                if small(a) {
                    borders.push((a, b));
                }
                if small(b) {
                    borders.push((b, a));
                }
            }
        };
        if i % regions.width > 0 {
            touch(i - 1);
        }
        if i >= regions.width {
            touch(i - regions.width);
        }
    }
    if borders.is_empty() {
        return false;
    }
    borders.sort_unstable();
    let mut groups: Vec<&[(u32, u32)]> = borders.chunk_by(|a, b| a.0 == b.0).collect();
    groups.sort_by_key(|g| (regions.areas[g[0].0 as usize], g[0].0));

    let colors: Vec<_> = indexed.palette.iter().map(|&c| perceptual(c)).collect();
    let color = |r: u32| &colors[usize::from(regions.colors[r as usize])];
    // Una regione già scelta come destinazione non cambia colore, e una che
    // cambia non può essere destinazione: così ogni giro riduce le regioni.
    let mut target = vec![false; regions.colors.len()];
    let mut repaint: Vec<Option<u16>> = vec![None; regions.colors.len()];
    for group in groups {
        let region = group[0].0;
        if target[region as usize] {
            continue;
        }
        let mut best: Option<(f32, u32)> = None;
        for shared in group.chunk_by(|a, b| a.1 == b.1) {
            let other = shared[0].1;
            if repaint[other as usize].is_some() {
                continue;
            }
            let distance = distance_sq(color(region), color(other)).sqrt();
            let score = shared.len() as f32 / (0.05 + distance);
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, other));
            }
        }
        if let Some((_, other)) = best {
            target[other as usize] = true;
            repaint[region as usize] = Some(regions.colors[other as usize]);
        }
    }
    for (pixel, &label) in indexed.pixels.iter_mut().zip(labels) {
        if let Some(color) = repaint[label as usize] {
            *pixel = color;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indexed(rows: &[&str]) -> (Indexed, usize, usize) {
        let pixels: Vec<u16> = rows
            .iter()
            .flat_map(|r| r.bytes().map(|b| u16::from(b - b'0')))
            .collect();
        let palette = vec![
            [255, 255, 255, 255],
            [0, 0, 0, 255],
            [200, 0, 0, 255],
            [0, 0, 200, 255],
        ];
        (Indexed { palette, pixels }, rows[0].len(), rows.len())
    }

    #[test]
    fn diagonal_strokes_stay_connected() {
        let (mut input, w, h) = indexed(&["100000", "010000", "001000", "000100"]);
        let regions = segment(&mut input, w, h, 1);
        // Il tratto resta intero e divide lo sfondo in due.
        assert_eq!(regions.areas[1..], [4, 14, 6]);
    }

    #[test]
    fn small_regions_are_absorbed() {
        let (mut input, w, h) = indexed(&["00000", "02300", "00000", "01111", "01111"]);
        let regions = segment(&mut input, w, h, 4);
        assert_eq!(regions.areas.len() - 1, 2);
        assert_eq!(regions.areas.iter().sum::<u32>(), 25);
    }

    #[test]
    fn a_checkerboard_terminates() {
        let pixels = (0..400).map(|i| ((i + i / 20) % 2) as u16).collect();
        let palette = vec![[0, 0, 0, 255], [255; 4]];
        let mut input = Indexed { palette, pixels };
        let regions = segment(&mut input, 20, 20, 4);
        assert_eq!(regions.areas.iter().sum::<u32>(), 400);
    }
}
