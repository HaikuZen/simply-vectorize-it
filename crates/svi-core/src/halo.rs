//! Aloni lasciati dal JPEG accanto ai bordi netti.
//!
//! La compressione esagera il salto di colore: lungo una lettera bianca lo
//! sfondo scuro diventa ancora più scuro, per un pixel o due. Con molto dettaglio
//! questi filetti diventano regioni, e il contorno della lettera vi inciampa.

use std::collections::BTreeMap;

use crate::color::{Perceptual, distance_sq, even_darks, perceptual};
use crate::palette::Indexed;
use crate::regions::Regions;

/// Estensione e spessore medio massimi, in pixel.
const LARGEST: u32 = 60;
const THICKEST: f32 = 3.0;
/// Differenza minima di colore ai due lati del bordo netto.
const SHARP: f32 = 0.3;
/// Differenza massima dallo sfondo rispetto al salto.
const OVERSHOOT: f32 = 0.4;
/// Parte minima del contorno verso la forma e verso lo sfondo.
const SIDE: f32 = 0.25;

/// Dà a ogni alone il colore dello sfondo che lo affianca. Dice se ce n'erano.
pub fn absorb(regions: &Regions, indexed: &mut Indexed) -> bool {
    let (w, labels) = (regions.width, &regions.labels);
    let count = regions.areas.len();
    let small = |r: u32| regions.areas[r as usize] <= LARGEST;
    let mut borders: Vec<BTreeMap<u32, u32>> = vec![BTreeMap::new(); count];
    for (i, &label) in labels.iter().enumerate() {
        let before = [(i % w > 0).then(|| i - 1), i.checked_sub(w)];
        for other in before.into_iter().flatten().map(|j| labels[j]) {
            if other != label {
                for (a, b) in [(label, other), (other, label)] {
                    if small(a) {
                        *borders[a as usize].entry(b).or_default() += 1;
                    }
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
            if r == 0 || !small(r) || 2.0 * area as f32 > THICKEST * length {
                return r;
            }
            let wide = around.iter().filter(|(_, n)| **n as f32 >= SIDE * length);
            let sides: Vec<(u32, u32)> = wide.map(|(&side, &n)| (n, side)).collect();
            let halo = |ground: u32| {
                sides.iter().any(|&(_, shape)| {
                    let jump = gap(shape, ground);
                    jump >= SHARP && gap(r, shape) > jump && gap(r, ground) <= OVERSHOOT * jump
                })
            };
            // Ognuno finisce in una regione più estesa, quindi non ci sono giri.
            let larger = |ground: u32| (regions.areas[ground as usize], ground) > (area, r);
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

    /// Bianco, un filetto largo due pixel e uno sfondo: quante regioni restano.
    fn count(thread: [u8; 4], ground: [u8; 4]) -> usize {
        let (w, h) = (24, 16);
        let mut indexed = Indexed {
            palette: vec![[255; 4], thread, ground],
            pixels: (0..w * h)
                .map(|i| match i % w {
                    0..10 => 0,
                    10..12 => 1,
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
        assert_eq!(count([20, 24, 40, 255], [40, 48, 78, 255]), 2);
        // Una via di mezzo, o un colore diverso: è un tratto.
        assert_eq!(count([90, 100, 130, 255], [40, 48, 78, 255]), 3);
        assert_eq!(count([150, 20, 20, 255], [40, 48, 78, 255]), 3);
    }
}
