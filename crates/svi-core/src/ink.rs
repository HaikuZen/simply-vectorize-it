//! Due soli colori lungo ogni scritta: l'inchiostro e lo sfondo.
//!
//! Il JPEG conserva la tinta a metà risoluzione: nei tratti sottili si mescola
//! con quella dello sfondo, in ogni lettera in misura diversa, e negli spazi più
//! stretti restano macchie intermedie che legano le lettere tra loro.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;

use crate::denoise::{join, split};
use crate::letters::{self, Found, Source};
use crate::mixture::{Blend, blend, unblend};
use crate::palette::Indexed;
use crate::regions::{self, Regions};

/// Ogni passaggio rende riconoscibili altre lettere della stessa riga.
const PASSES: usize = 3;
/// Pixel meno sbiaditi da cui si ricava l'inchiostro. Gli estremi sono spesso
/// oscillazioni del JPEG.
const STRONG: Range<usize> = 70..90;
/// Pixel con cui un colore fuori dalle scritte è affidabile.
const MIN_PLAIN: u32 = 100;
/// Un inchiostro simile a un colore affidabile, ma più sbiadito, è quello: scarto
/// massimo di luminosità o di direzione della tinta, distanza massima tra le
/// tinte, e quanta tinta deve restare.
const SAME_DIRECTION: f32 = 0.03;
const SAME_TINT: f32 = 0.08;
const KEPT_TINT: Range<f32> = 0.6..1.1;
/// Con meno differenza di luminosità non si distinguono i pixel.
const CLEAR: f32 = 0.15;
/// Quanto un colore può uscire dal segmento tra inchiostro e sfondo: in
/// luminosità, rispetto alla differenza tra i due, e in tinta.
const BEYOND: f32 = 0.2;
const ASIDE: f32 = 0.06;
/// Una fila più corta può essere un ornamento.
const MIN_LETTERS: usize = 6;
/// Estensione massima di una macchia tra le lettere, rispetto alla lettera media.
const STAIN: usize = 4;

/// Immagine da cui sono nate le regioni.
pub struct Image<'a> {
    pub raw: &'a [[u8; 4]],
    /// Colore di ogni pixel, senza sfumature dei bordi.
    pub resolved: &'a [[u8; 4]],
    /// Lontano dai bordi.
    pub solid: &'a dyn Fn(usize) -> bool,
    /// Il numero di colori è quello scelto dall'utente: non se ne aggiungono.
    pub fixed: bool,
}

/// Una scritta: lettere vicine con lo stesso inchiostro.
struct Line {
    group: u32,
    area: usize,
    letters: usize,
    ink: u16,
    ground: u16,
}

/// Ripulisce le scritte; le regioni vanno poi ricalcolate.
pub fn clean(indexed: &mut Indexed, mut regions: Regions, image: &Image) {
    for _ in 0..PASSES {
        if !pass(indexed, &regions, image) {
            break;
        }
        regions = regions::segment(indexed, regions.width, regions.height, 0);
    }
}

/// Dice se qualcosa è cambiato.
fn pass(indexed: &mut Indexed, regions: &Regions, image: &Image) -> bool {
    let found = letters::find_faded(&Source {
        flat: regions,
        palette: &indexed.palette,
        pixels: image.resolved,
        solid: image.solid,
    });
    let lines = lines(indexed, regions, image, &found);
    let colors: Vec<Blend> = indexed.palette.iter().map(|&c| split(&blend(c))).collect();
    let mut changed = false;
    for (i, &label) in regions.labels.iter().enumerate() {
        let Some(row) = lines.get(&found.zones[i]) else {
            continue;
        };
        let group = found.groups[label as usize];
        let own = row.iter().find(|line| line.group == group);
        if group > 0 && own.is_none() {
            // Una lettera della riga accanto.
            continue;
        }
        let before = indexed.pixels[i];
        let here = own.map_or(before, |line| line.ink);
        let area = regions.areas[label as usize] as usize;
        let stain = |line: &Line| line.ground == before || area * line.letters <= STAIN * line.area;
        if own.is_none() && !row.iter().any(stain) {
            continue;
        }
        let level = |c: &Blend, line: &Line| {
            let [ink, ground] = [line.ink, line.ground].map(|c| colors[usize::from(c)][0]);
            (c[0] - ground) / (ink - ground)
        };
        let between = |line: &&Line| {
            let [ink, ground] = [line.ink, line.ground].map(|c| &colors[usize::from(c)]);
            let c = &colors[usize::from(here)];
            let (t, aside) = tint(c, ink, ground);
            let aside = if (0.0..=1.0).contains(&t) {
                aside
            } else {
                let end = if t > 1.0 { ink } else { ground };
                (c[1] - end[1]).hypot(c[2] - end[2])
            };
            (ink[0] - ground[0]).abs() >= CLEAR
                && aside < ASIDE
                && (-BEYOND..1.0 + BEYOND).contains(&level(c, line))
        };
        let after = match row.iter().find(between) {
            Some(line) if level(&split(&blend(image.raw[i])), line) >= 0.5 => line.ink,
            Some(line) => line.ground,
            None => here,
        };
        changed |= after != before;
        indexed.pixels[i] = after;
    }
    changed
}

/// Quota di tinta di `c` nella direzione da `ground` a `ink`, e scarto laterale.
fn tint(c: &Blend, ink: &Blend, ground: &Blend) -> (f32, f32) {
    let [d, o] = [ink, c].map(|c| [c[1] - ground[1], c[2] - ground[2]]);
    let t = (d[0] * o[0] + d[1] * o[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9);
    (t, (o[0] - t * d[0]).hypot(o[1] - t * d[1]))
}

/// Scritte di ogni riga, dalla più estesa, con i loro colori.
fn lines(
    indexed: &mut Indexed,
    regions: &Regions,
    image: &Image,
    found: &Found,
) -> BTreeMap<u32, Vec<Line>> {
    let (w, labels) = (regions.width, &regions.labels);
    let mut members: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut around: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    // Pixel lontani dai bordi e fuori dalle scritte, per colore.
    let mut plain = vec![0u32; indexed.palette.len()];
    for (i, &label) in labels.iter().enumerate() {
        let group = found.groups[label as usize];
        if group > 0 {
            members.entry(group).or_default().push(i);
        } else if (image.solid)(i) {
            plain[usize::from(indexed.pixels[i])] += 1;
        }
        let before = [(i % w > 0).then(|| i - 1), i.checked_sub(w)];
        for other in before.into_iter().flatten().map(|j| labels[j]) {
            match (group, found.groups[other as usize]) {
                (1.., 0) => *around.entry((group, other)).or_default() += 1,
                (0, other @ 1..) => *around.entry((other, label)).or_default() += 1,
                _ => {}
            }
        }
    }
    let mut lines: BTreeMap<u32, Vec<Line>> = BTreeMap::new();
    for (group, pixels) in members {
        let letters = found.groups.iter().filter(|g| **g == group).count();
        if letters < MIN_LETTERS {
            continue;
        }
        let beside = around.range((group, 0)..=(group, u32::MAX));
        let Some((_, label)) = beside.map(|(&(_, l), &n)| (n, l)).max() else {
            continue;
        };
        let ground = regions.colors[label as usize];
        let color = |c: u16| split(&blend(indexed.palette[usize::from(c)]));
        let colors: Vec<Blend> = pixels
            .iter()
            .map(|&i| split(&blend(image.raw[i])))
            .collect();
        let own = strongest(&colors, &color(ground));
        let full = (0..).zip(&plain).filter(|(_, n)| **n >= MIN_PLAIN);
        let full = full.filter_map(|(index, _)| {
            let c = color(index);
            let (t, aside) = tint(&own, &c, &color(ground));
            let gap = (c[1] - own[1]).hypot(c[2] - own[2]);
            let same = aside.max((c[0] - own[0]).abs()) < SAME_DIRECTION
                && gap < SAME_TINT
                && KEPT_TINT.contains(&t);
            same.then_some((gap, index))
        });
        let ink = match full.min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((_, index)) => index,
            None if image.fixed => commonest(pixels.iter().map(|&i| indexed.pixels[i])),
            None => indexed.add(unblend(&join(&own))),
        };
        let line = Line {
            group,
            area: pixels.len(),
            letters,
            ink,
            ground,
        };
        lines.entry(found.zones[pixels[0]]).or_default().push(line);
    }
    for row in lines.values_mut() {
        row.sort_by_key(|line| (Reverse(line.area), line.group));
    }
    lines
}

/// Colore dei pixel che si allontanano di più dallo sfondo, scelti a parte per
/// luminosità e tinta.
fn strongest(colors: &[Blend], ground: &Blend) -> Blend {
    let pick = |parts: Range<usize>| -> Blend {
        let mut way = [0.0; 4];
        for c in colors {
            for k in parts.clone() {
                way[k] += (c[k] - ground[k]) / colors.len() as f32;
            }
        }
        let far = |c: &Blend| -> f32 { parts.clone().map(|k| (c[k] - ground[k]) * way[k]).sum() };
        let mut order: Vec<(f32, usize)> = (0..).zip(colors).map(|(i, c)| (far(c), i)).collect();
        order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let from = colors.len() * STRONG.start / 100;
        let to = (colors.len() * STRONG.end / 100).max(from + 1);
        let mut sum = [0.0; 4];
        for &(_, i) in &order[from..to] {
            for (sum, c) in sum.iter_mut().zip(colors[i]) {
                *sum += c / (to - from) as f32;
            }
        }
        sum
    };
    let (light, tint) = (pick(0..1), pick(1..3));
    [light[0], tint[1], tint[2], light[3]]
}

fn commonest(colors: impl Iterator<Item = u16>) -> u16 {
    let mut counts: BTreeMap<u16, u32> = BTreeMap::new();
    for color in colors {
        *counts.entry(color).or_default() += 1;
    }
    let most = counts
        .into_iter()
        .max_by_key(|&(color, n)| (n, Reverse(color)));
    most.map_or(0, |(color, _)| color)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUND: [u8; 4] = [190, 190, 190, 255];
    const WIDTH: usize = 120;

    /// Barre alte 10 pixel, una ogni 8: colore di ogni barra nella tavolozza e
    /// nell'immagine. Restituisce i colori dei pixel dopo la pulizia.
    fn cleaned(bars: &[[u8; 4]], fixed: bool, stain: bool) -> Vec<[u8; 4]> {
        let mut palette = vec![GROUND];
        let mut pixels = vec![0; WIDTH * 40];
        for (k, bar) in bars.iter().enumerate() {
            let known = palette.iter().position(|c| c == bar);
            let color = known.unwrap_or(palette.len());
            if known.is_none() {
                palette.push(*bar);
            }
            for i in 0..30 {
                pixels[(10 + i / 3) * WIDTH + 8 * k + 2 + i % 3] = color as u16;
            }
        }
        if stain {
            // Tra la prima e la seconda lettera, a metà tra inchiostro e sfondo.
            palette.push([120, 120, 120, 255]);
            for y in 14..16 {
                for x in 5..10 {
                    pixels[y * WIDTH + x] = palette.len() as u16 - 1;
                }
            }
        }
        let raw: Vec<_> = pixels.iter().map(|&p| palette[usize::from(p)]).collect();
        let mut indexed = Indexed { palette, pixels };
        let regions = regions::segment(&mut indexed, WIDTH, 40, 0);
        let image = Image {
            raw: &raw,
            resolved: &raw,
            solid: &|_| true,
            fixed,
        };
        clean(&mut indexed, regions, &image);
        let color = |&p: &u16| indexed.palette[usize::from(p)];
        indexed.pixels.iter().map(color).collect()
    }

    /// Colore al centro di ogni barra.
    fn inks(bars: &[[u8; 4]], fixed: bool) -> Vec<[u8; 4]> {
        let pixels = cleaned(bars, fixed, false);
        (0..bars.len())
            .map(|k| pixels[15 * WIDTH + 8 * k + 3])
            .collect()
    }

    fn gray(v: u8) -> [u8; 4] {
        [v, v, v, 255]
    }

    #[test]
    fn faded_letters_share_one_ink() {
        let bars = [20, 50, 20, 60, 20, 40, 20, 55, 20, 20].map(gray);
        for fixed in [false, true] {
            let inks = inks(&bars, fixed);
            assert!(inks.iter().all(|c| *c == inks[0]), "{inks:?}");
            assert!(inks[0][0] <= 40, "{inks:?}");
        }
    }

    #[test]
    fn two_real_colors_stay_two() {
        let (red, blue) = ([170, 20, 30, 255], [20, 40, 150, 255]);
        let mut bars = [red; 14];
        bars[7..].fill(blue);
        assert_eq!(inks(&bars, false), bars);
    }

    #[test]
    fn a_short_row_is_left_alone() {
        let bars = [20, 50, 20, 60, 20].map(gray);
        assert_eq!(inks(&bars, false), bars);
    }

    #[test]
    fn stains_between_letters_go() {
        let pixels = cleaned(&[gray(0); 10], false, true);
        let between = pixels[14 * WIDTH + 7];
        assert!(between == GROUND || between == gray(0), "{between:?}");
        assert_eq!(pixels[30 * WIDTH + 60], GROUND);
    }
}
