//! Riconoscimento delle scritte in un'immagine dipinta.
//!
//! Con molto dettaglio le lettere si spezzano in sfumature. Nella divisione
//! piatta sono invece regioni intere: si riconoscono perché contrastano con ciò
//! che hanno intorno e stanno in fila con altre di altezza simile. Si cercano
//! solo righe orizzontali.

use std::collections::BTreeMap;

use crate::color::{Perceptual, distance_sq, even_darks, perceptual};
use crate::regions::Regions;

/// Altezza in pixel. Le lettere più grandi reggono bene anche il dettaglio.
const HEIGHT: std::ops::RangeInclusive<usize> = 5..=48;
/// Larghezza massima rispetto all'altezza: due o tre lettere che si toccano.
const MAX_WIDTH: usize = 3;
/// Differenza minima di colore con i vicini, in media lungo il contorno.
const CONTRAST: f32 = 0.2;
/// Oltre questa differenza due lettere vicine hanno colori diversi.
const SAME_INK: f32 = 0.08;
/// Una fila più corta può essere un caso.
const MIN_LETTERS: usize = 5;
/// Scarto massimo dei pixel dal colore della lettera, rispetto al contrasto.
/// Volti e oggetti dipinti sono meno uniformi dell'inchiostro.
const UNEVEN: f32 = 0.25;
/// Margine attorno a ogni riga in cui lo sfondo resta quello piatto.
const MARGIN: usize = 3;

/// Immagine da cui sono nate le regioni.
pub struct Source<'a> {
    pub flat: &'a Regions,
    pub palette: &'a [[u8; 4]],
    /// Colore di ogni pixel.
    pub pixels: &'a [[u8; 4]],
    /// Lontano dai bordi.
    pub solid: &'a dyn Fn(usize) -> bool,
}

#[derive(Clone, Copy)]
struct Shape {
    x: (usize, usize),
    y: (usize, usize),
    /// Somma delle differenze di colore lungo il contorno, e sua lunghezza.
    contrast: (f32, u32),
    /// Somma dei quadrati degli scarti dal colore della regione, e loro numero.
    spread: (f32, u32),
}

impl Shape {
    fn height(&self) -> usize {
        self.y.1 - self.y.0 + 1
    }

    fn is_letter(&self) -> bool {
        let contrast = self.contrast.0 / self.contrast.1.max(1) as f32;
        let spread = (self.spread.0 / self.spread.1.max(1) as f32).sqrt();
        HEIGHT.contains(&self.height())
            && self.x.1 - self.x.0 < MAX_WIDTH * self.height()
            && contrast >= CONTRAST
            && self.spread.1 > 0
            && spread <= UNEVEN * contrast
    }

    /// `next` continua la riga: altezza simile, allineata in alto o in basso.
    fn continues(&self, next: &Shape) -> bool {
        let (a, b) = (self.height(), next.height());
        let slack = (a.max(b) / 8).max(1);
        next.x.0 + a.min(b) / 3 > self.x.1
            && a.max(b) <= 2 * a.min(b)
            && (self.y.0.abs_diff(next.y.0) <= slack || self.y.1.abs_diff(next.y.1) <= slack)
    }
}

struct Found {
    /// Per ogni regione il gruppo di lettere che ne condivide riga e colore;
    /// zero se non è una lettera.
    groups: Vec<u32>,
    /// Per ogni pixel la riga in cui cade, zero se nessuna.
    zones: Vec<u32>,
}

fn find(source: &Source) -> Found {
    let regions = source.flat;
    let (w, labels) = (regions.width, &regions.labels);
    let count = regions.areas.len();
    let even = |c: [u8; 4]| -> Perceptual { even_darks(perceptual(c)) };
    let palette: Vec<Perceptual> = source.palette.iter().map(|&c| even(c)).collect();
    let ink = |region: usize| &palette[usize::from(regions.colors[region])];

    let empty = Shape {
        x: (usize::MAX, 0),
        y: (usize::MAX, 0),
        contrast: (0.0, 0),
        spread: (0.0, 0),
    };
    let mut shapes = vec![empty; count];
    for (i, &label) in labels.iter().enumerate() {
        let (x, y, label) = (i % w, i / w, label as usize);
        let shape = &mut shapes[label];
        shape.x = (shape.x.0.min(x), shape.x.1.max(x));
        shape.y = (shape.y.0.min(y), shape.y.1.max(y));
        if (source.solid)(i) {
            shape.spread.0 += distance_sq(&even(source.pixels[i]), ink(label));
            shape.spread.1 += 1;
        }
        let before = [(x > 0).then(|| i - 1), (y > 0).then(|| i - w)];
        for other in before.into_iter().flatten().map(|j| labels[j] as usize) {
            if other != label {
                let gap = distance_sq(ink(label), ink(other)).sqrt();
                for region in [label, other] {
                    shapes[region].contrast.0 += gap;
                    shapes[region].contrast.1 += 1;
                }
            }
        }
    }

    // Da ogni lettera si guarda a destra, a più altezze.
    let mut rows: Vec<u32> = (0..count as u32).collect();
    let mut inks = rows.clone();
    let mut pairs = Vec::new();
    for (a, shape) in shapes.iter().enumerate().skip(1) {
        if !shape.is_letter() {
            continue;
        }
        let height = shape.height();
        for part in [1, 3, 5, 7] {
            let row = (shape.y.0 + height * part / 8) * w;
            // Tra due lettere c'è una sola regione, lo sfondo.
            let (mut last, mut crossed) = (a, 0);
            let mut middle = a;
            for x in shape.x.1.saturating_sub(height / 3)..w.min(shape.x.1 + height + 1) {
                let b = labels[row + x] as usize;
                if b == last {
                    continue;
                }
                if crossed == 1 {
                    middle = last;
                }
                last = b;
                if b == a {
                    crossed = 0;
                    continue;
                }
                crossed += 1;
                if crossed == 2 {
                    if shapes[b].is_letter() && shape.continues(&shapes[b]) {
                        join(&mut rows, a as u32, b as u32);
                        pairs.push((a, b, middle));
                        if distance_sq(ink(a), ink(b)) < SAME_INK * SAME_INK {
                            join(&mut inks, a as u32, b as u32);
                        }
                    }
                    break;
                }
            }
        }
    }
    let mut sizes = vec![0; count];
    for i in 0..count as u32 {
        sizes[root(&mut inks, i) as usize] += 1;
    }
    // Una riga vale se ha abbastanza lettere dello stesso colore.
    let mut valid = vec![false; count];
    for i in 0..count as u32 {
        if sizes[root(&mut inks, i) as usize] >= MIN_LETTERS {
            valid[root(&mut rows, i) as usize] = true;
        }
    }
    // Lo sfondo tra le lettere del colore più frequente non è una lettera: una
    // sfumatura dietro il testo può finire in fila come le lettere.
    let mut main = BTreeMap::new();
    for i in 0..count as u32 {
        let (row, ink) = (root(&mut rows, i), root(&mut inks, i));
        let best = main.entry(row).or_insert(ink);
        if sizes[ink as usize] > sizes[*best as usize] {
            *best = ink;
        }
    }
    let mut ground = vec![false; count];
    for &(a, b, middle) in &pairs {
        let row = root(&mut rows, a as u32);
        let inked = [a, b].map(|i| root(&mut inks, i as u32));
        if valid[row as usize] && inked == [main[&row]; 2] {
            ground[middle] = true;
        }
    }
    let mut zones = vec![0; labels.len()];
    for &(a, b, _) in &pairs {
        let row = root(&mut rows, a as u32);
        if valid[row as usize] {
            let (a, b) = (&shapes[a], &shapes[b]);
            let x0 = a.x.0.min(b.x.0).saturating_sub(MARGIN);
            let x1 = w.min(a.x.1.max(b.x.1) + MARGIN + 1);
            let y0 = a.y.0.min(b.y.0).saturating_sub(MARGIN);
            let y1 = regions.height.min(a.y.1.max(b.y.1) + MARGIN + 1);
            for y in y0..y1 {
                zones[y * w + x0..y * w + x1].fill(row);
            }
        }
    }
    let groups = (0..count as u32)
        .map(|i| {
            let row = root(&mut rows, i);
            let ink = root(&mut inks, i);
            // Una sola forma di un altro colore è di solito sfondo.
            if valid[row as usize] && sizes[ink as usize] > 1 && !ground[i as usize] {
                ink
            } else {
                0
            }
        })
        .collect();
    Found { groups, zones }
}

fn root(parents: &mut [u32], mut i: u32) -> u32 {
    while parents[i as usize] != i {
        parents[i as usize] = parents[parents[i as usize] as usize];
        i = parents[i as usize];
    }
    i
}

fn join(parents: &mut [u32], a: u32, b: u32) {
    let (a, b) = (root(parents, a), root(parents, b));
    parents[a.max(b) as usize] = a.min(b);
}

/// Riporta nella divisione dettagliata le lettere di quella piatta. Lungo ogni
/// riga anche lo sfondo torna piatto: una macchia che tocca una lettera ne
/// spezzerebbe il contorno.
pub fn restore(detailed: &mut [u32], source: &Source) {
    let Found { groups, zones } = find(source);
    let labels = &source.flat.labels;
    // Per ogni riga e regione piatta, le regioni dettagliate che la coprono.
    let mut behind: Vec<(u32, u32, u32)> = (0..labels.len())
        .filter(|&i| zones[i] > 0 && groups[labels[i] as usize] == 0)
        .map(|i| (zones[i], labels[i], detailed[i]))
        .collect();
    behind.sort_unstable();
    let mut next = detailed.iter().max().map_or(0, |&l| l + 1);
    let mut chosen = BTreeMap::new();
    for part in behind.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let (row, label, _) = part[0];
        let area = source.flat.areas[label as usize] as usize;
        let name = if 2 * part.len() > area {
            // Spazio dentro o tra le lettere, o loro contorno.
            next += 1;
            next - 1
        } else {
            let runs = part.chunk_by(|a, b| a == b);
            runs.map(|run| (run.len(), run[0].2))
                .max()
                .unwrap_or_default()
                .1
        };
        chosen.insert((row, label), name);
    }
    for (i, name) in detailed.iter_mut().enumerate() {
        let group = groups[labels[i] as usize];
        if group > 0 {
            *name = next + group;
        } else if let Some(&behind) = chosen.get(&(zones[i], labels[i])) {
            *name = behind;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Indexed;
    use crate::regions;

    /// Barre nere alte 10 pixel su grigio, ognuna con il proprio scostamento
    /// verticale: quanti gruppi di lettere si trovano, e quante lettere.
    fn letters(shifts: &[usize]) -> (usize, usize) {
        let (w, h) = (120, 40);
        let pixels = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let bar = x / 8;
                let inside = shifts
                    .get(bar)
                    .is_some_and(|s| (10 + s..20 + s).contains(&y));
                u16::from(inside && (2..5).contains(&(x % 8)))
            })
            .collect();
        let mut indexed = Indexed {
            palette: vec![[190, 190, 190, 255], [0, 0, 0, 255]],
            pixels,
        };
        let flat = regions::segment(&mut indexed, w, h, 0);
        let colors: Vec<_> = indexed
            .pixels
            .iter()
            .map(|&p| indexed.palette[usize::from(p)])
            .collect();
        let found = find(&Source {
            flat: &flat,
            palette: &indexed.palette,
            pixels: &colors,
            solid: &|_| true,
        });
        let mut groups: Vec<_> = found.groups.into_iter().filter(|&g| g > 0).collect();
        let count = groups.len();
        groups.dedup();
        (groups.len(), count)
    }

    #[test]
    fn only_aligned_rows_are_letters() {
        assert_eq!(letters(&[0; 8]), (1, 8));
        assert_eq!(letters(&[0; 3]), (0, 0));
        assert_eq!(letters(&[0, 9, 2, 12, 4, 15, 1, 7]), (0, 0));
    }

    #[test]
    fn restored_letters_are_whole() {
        // Sfondo in due toni e lettere spezzate a metà nella divisione fine.
        let w = 80;
        let letter = |i: usize| (10..20).contains(&(i / w)) && (2..5).contains(&(i % w % 8));
        let mut indexed = Indexed {
            palette: vec![[190, 190, 190, 255], [0, 0, 0, 255]],
            pixels: (0..w * 60).map(|i| u16::from(letter(i))).collect(),
        };
        let flat = regions::segment(&mut indexed, w, 60, 0);
        let colors: Vec<_> = (0..w * 60)
            .map(|i| indexed.palette[usize::from(letter(i))])
            .collect();
        let mut detailed: Vec<u32> = (0..w * 60)
            .map(|i| u32::from(i / w < 14) + 2 * u32::from(letter(i)))
            .collect();
        let before = detailed.clone();
        restore(
            &mut detailed,
            &Source {
                flat: &flat,
                palette: &indexed.palette,
                pixels: &colors,
                solid: &|_| true,
            },
        );
        let at = |x: usize, y: usize| detailed[y * w + x];
        assert_eq!(at(3, 10), at(3, 19));
        assert_eq!(at(3, 10), at(75, 15));
        assert_ne!(at(3, 10), at(6, 10));
        assert_eq!(at(6, 10), at(6, 19));
        // Lontano dalla riga non cambia nulla.
        assert_eq!(detailed[30 * w..], before[30 * w..]);
    }
}
