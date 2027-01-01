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
    // Si uniscono le file orizzontali di pixel uguali, molto meno numerose dei
    // pixel, numerate nell'ordine in cui cominciano.
    let mut run_of = Vec::with_capacity(pixels.len());
    let mut runs: Vec<(u16, u32)> = Vec::new();
    for row in pixels.chunks(w) {
        for same in row.chunk_by(|a, b| a == b) {
            run_of.resize(run_of.len() + same.len(), runs.len() as u32);
            runs.push((same[0], same.len() as u32));
        }
    }
    let mut sets = Sets((0..runs.len() as u32).collect());
    let mut last = (0, 0);
    for (&below, &above) in run_of[w.min(run_of.len())..].iter().zip(&run_of) {
        if (below, above) != last {
            last = (below, above);
            if runs[below as usize].0 == runs[above as usize].0 {
                sets.union(below, above);
            }
        }
    }
    let mut size = vec![0u32; runs.len()];
    for (run, &(_, length)) in runs.iter().enumerate() {
        size[sets.find(run as u32) as usize] += length;
    }
    let mut saddles = vec![Saddle::None; (w + 1) * (h + 1)];
    let mut joins = Vec::new();
    for y in 1..h {
        let (above, below) = (&pixels[(y - 1) * w..y * w], &pixels[y * w..(y + 1) * w]);
        for (x, (up, down)) in (1..).zip(above.windows(2).zip(below.windows(2))) {
            let (a, b, c, d) = (up[0], up[1], down[0], down[1]);
            if a == b || a == c || d == b || d == c || (a != d && b != c) {
                continue;
            }
            let i = y * w + x;
            let [a_run, b_run, c_run, d_run] = [i - w - 1, i - w, i - 1, i].map(|i| run_of[i]);
            let mut smallest = |i, j| size[sets.find(i) as usize].min(size[sets.find(j) as usize]);
            let saddle = choose(a == d, b == c, || {
                smallest(a_run, d_run) <= smallest(b_run, c_run)
            });
            saddles[y * (w + 1) + x] = saddle;
            joins.push(if saddle == Saddle::Main {
                (a_run, d_run)
            } else {
                (b_run, c_run)
            });
        }
    }
    for (i, j) in joins {
        sets.union(i, j);
    }

    // La radice è la prima fila della regione, quindi già numerata.
    let mut names = vec![0u32; runs.len()];
    let (mut colors, mut areas) = (vec![0], vec![0]);
    for (run, &(color, length)) in runs.iter().enumerate() {
        let root = sets.find(run as u32) as usize;
        if root == run {
            names[run] = colors.len() as u32;
            colors.push(color);
            areas.push(0);
        }
        names[run] = names[root];
        areas[names[run] as usize] += length;
    }
    let labels = run_of.into_iter().map(|run| names[run as usize]).collect();
    Regions {
        width: w,
        height: h,
        labels,
        colors,
        areas,
        saddles,
    }
}

/// Assegna un colore a ogni regione e unisce quelle vicine con la stessa chiave.
/// Il colore di un gruppo è quello della sua prima regione. Nessuna regione si spezza, nemmeno dove è unita solo in diagonale.
/// Restituisce anche la nuova regione di ognuna di quelle di partenza.
pub fn regroup(regions: &Regions, colors: &[u16], keys: &[u32]) -> (Regions, Vec<u32>) {
    let (w, h) = (regions.width, regions.height);
    let labels = &regions.labels;
    let mut sets = Sets((0..colors.len() as u32).collect());
    let same = |a: u32, b: u32| keys[a as usize] == keys[b as usize];
    for i in 0..labels.len() {
        if i % w > 0 && same(labels[i], labels[i - 1]) {
            sets.union(labels[i], labels[i - 1]);
        }
        if i >= w && same(labels[i], labels[i - w]) {
            sets.union(labels[i], labels[i - w]);
        }
    }
    let mut size = vec![0u32; colors.len()];
    for region in 1..colors.len() as u32 {
        size[sets.find(region) as usize] += regions.areas[region as usize];
    }
    let mut saddles = regions.saddles.clone();
    let mut joins = Vec::new();
    for y in 1..h {
        for x in 1..w {
            let i = y * w + x;
            let [a, b, c, d] = [i - w - 1, i - w, i - 1, i].map(|i| labels[i]);
            let saddle = &mut saddles[y * (w + 1) + x];
            if same(a, b) || same(a, c) || same(d, b) || same(d, c) {
                *saddle = Saddle::None;
            } else if *saddle == Saddle::None {
                let mut smallest =
                    |i, j| size[sets.find(i) as usize].min(size[sets.find(j) as usize]);
                *saddle = choose(same(a, d), same(b, c), || smallest(a, d) <= smallest(b, c));
                match saddle {
                    Saddle::None => {}
                    Saddle::Main => joins.push((a, d)),
                    Saddle::Anti => joins.push((b, c)),
                }
            }
        }
    }
    for (a, b) in joins {
        sets.union(a, b);
    }

    let mut groups = vec![0; colors.len()];
    let mut out = Regions {
        width: w,
        height: h,
        labels: Vec::new(),
        colors: vec![0],
        areas: vec![0],
        saddles,
    };
    for region in 1..colors.len() {
        // La radice è la regione più bassa del gruppo, quindi già numerata.
        let root = sets.find(region as u32) as usize;
        if root == region {
            groups[region] = out.colors.len() as u32;
            out.colors.push(colors[region]);
            out.areas.push(0);
        }
        groups[region] = groups[root];
        out.areas[groups[region] as usize] += regions.areas[region];
    }
    out.labels = labels.iter().map(|&l| groups[l as usize]).collect();
    (out, groups)
}

/// Coppia da unire in un vertice a scacchiera, dati i colori uguali in
/// diagonale; `prefer_main` decide se lo sono entrambe.
fn choose(main: bool, anti: bool, prefer_main: impl FnOnce() -> bool) -> Saddle {
    match (main, anti) {
        (false, false) => Saddle::None,
        (true, true) if !prefer_main() => Saddle::Anti,
        (true, _) => Saddle::Main,
        (false, true) => Saddle::Anti,
    }
}

/// Ricolora le regioni piccole come il vicino più affine: molto confine in
/// comune e colore simile. Restituisce `false` se non c'è nulla da fare.
fn absorb_small(regions: &Regions, indexed: &mut Indexed, min_area: u32) -> bool {
    let small = |r: u32| regions.areas[r as usize] < min_area;
    let labels = &regions.labels;
    let mut borders: Vec<(u32, u32)> = Vec::new();
    let w = regions.width;
    let mut touch = |a: u32, b: u32| {
        if small(a) {
            borders.push((a, b));
        }
        if small(b) {
            borders.push((b, a));
        }
    };
    for row in labels.chunks(w) {
        for pair in row.windows(2).filter(|p| p[0] != p[1]) {
            touch(pair[1], pair[0]);
        }
    }
    for (&above, &below) in labels.iter().zip(&labels[w..]).filter(|(a, b)| a != b) {
        touch(below, above);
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
