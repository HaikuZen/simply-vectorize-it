//! Aloni lasciati dal JPEG accanto ai bordi netti.
//!
//! La compressione esagera il salto di colore: lungo una lettera bianca lo
//! sfondo scuro diventa ancora più scuro, per un pixel o due. Questi filetti
//! diventano regioni, e il contorno della lettera vi inciampa.

use std::collections::BTreeMap;

use crate::color::{Perceptual, distance_sq, even_darks, perceptual};
use crate::palette::Indexed;
use crate::regions::Regions;

/// Spessore medio massimo, in pixel.
const THICKEST: f32 = 3.0;
/// Differenza minima di colore ai due lati del bordo netto.
const SHARP: f32 = 0.3;
/// Differenza massima dallo sfondo rispetto al salto.
const OVERSHOOT: f32 = 0.4;
/// Lo stesso, moltiplicato per lo spessore: un alone largo è anche tenue, mentre
/// un tratto vero può essere largo e ben distinto.
const SPREAD: f32 = 0.3;
/// Lo sfondo è almeno tante volte più esteso: le fasce di una sfumatura no.
const GROUND: u32 = 2;
/// Parte minima del contorno verso la forma e verso lo sfondo.
const SIDE: f32 = 0.25;

/// Dà a ogni alone il colore dello sfondo che lo affianca. Dice se ce n'erano.
pub fn absorb(regions: &Regions, indexed: &mut Indexed) -> bool {
    let (w, labels) = (regions.width, &regions.labels);
    let count = regions.areas.len();
    let mut borders: Vec<BTreeMap<u32, u32>> = vec![BTreeMap::new(); count];
    for (i, &label) in labels.iter().enumerate() {
        let before = [(i % w > 0).then(|| i - 1), i.checked_sub(w)];
        for other in before.into_iter().flatten().map(|j| labels[j]) {
            if other != label {
                for (a, b) in [(label, other), (other, label)] {
                    *borders[a as usize].entry(b).or_default() += 1;
                }
            }
        }
    }
    let palette: Vec<Perceptual> = indexed
        .palette
        .iter()
        .map(|&c| even_darks(perceptual(c)))
        .collect();
    let gap = |a: u32, b: u32| {
        let [a, b] = [a, b].map(|r| &palette[usize::from(regions.colors[r as usize])]);
        distance_sq(a, b).sqrt()
    };
    let into: Vec<u32> = (0..count as u32)
        .map(|r| {
            let around = &borders[r as usize];
            let length = around.values().sum::<u32>() as f32;
            let area = regions.areas[r as usize];
            let thickness = 2.0 * area as f32 / length;
            if r == 0 || thickness > THICKEST {
                return r;
            }
            let wide = around.iter().filter(|(_, n)| **n as f32 >= SIDE * length);
            let sides: Vec<(u32, u32)> = wide.map(|(&side, &n)| (n, side)).collect();
            let halo = |ground: u32| {
                sides.iter().any(|&(_, shape)| {
                    let jump = gap(shape, ground);
                    let over = gap(r, ground) / jump;
                    jump >= SHARP
                        && gap(r, shape) > jump
                        && over <= OVERSHOOT
                        && over * thickness <= SPREAD
                })
            };
            // Ognuno finisce in una regione più estesa, quindi non ci sono giri.
            let larger = |ground: u32| regions.areas[ground as usize] >= GROUND * area;
            let grounds = sides.iter().filter(|(_, g)| larger(*g) && halo(*g));
            grounds.max().map_or(r, |&(_, ground)| ground)
        })
        .collect();
    let mut found = false;
    for (pixel, &label) in indexed.pixels.iter_mut().zip(labels) {
        let mut root = label;
        while into[root as usize] != root {
            root = into[root as usize];
        }
        if root != label {
            *pixel = regions.colors[root as usize];
            found = true;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions;

    /// Bianco, un filetto e uno sfondo: quante regioni restano.
    fn count(thread: [u8; 4], ground: [u8; 4], width: usize, height: usize) -> usize {
        let (w, h) = (24, height);
        let mut indexed = Indexed {
            palette: vec![[255; 4], thread, ground],
            pixels: (0..w * h)
                .map(|i| match i % w {
                    0..10 => 0,
                    x if x < 10 + width => 1,
                    _ => 2,
                })
                .collect(),
        };
        let regions = regions::segment(&mut indexed, w, h, 0);
        absorb(&regions, &mut indexed);
        regions::segment(&mut indexed, w, h, 0).areas.len() - 1
    }

    #[test]
    fn only_overshoots_are_absorbed() {
        // Più scuro dello sfondo accanto al bianco: è un alone.
        let (dark, ground) = ([24, 29, 48, 255], [40, 48, 78, 255]);
        assert_eq!(count(dark, ground, 1, 16), 2);
        // Anche se è lungo.
        assert_eq!(count(dark, ground, 1, 400), 2);
        // Largo e ben distinto: è un tratto.
        assert_eq!(count([8, 10, 16, 255], ground, 3, 16), 3);
        // Lo sfondo è sottile quanto il filetto: è una sfumatura.
        assert_eq!(count(dark, ground, 8, 16), 3);
        // Una via di mezzo, o un colore diverso: è un tratto.
        assert_eq!(count([90, 100, 130, 255], ground, 1, 16), 3);
        assert_eq!(count([150, 20, 20, 255], ground, 1, 16), 3);
    }
}
