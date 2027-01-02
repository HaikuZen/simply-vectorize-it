//! Stampe a pochi inchiostri: incisioni, etichette, disegni a tratteggio.
//!
//! Un tratto largo uno o due pixel non arriva mai al colore pieno, e il JPEG ne
//! sbiadisce la tinta: preso pixel per pixel diventa una fila di toppe grigie.
//! Qui ogni pixel è una miscela di due inchiostri; un tratto intero ne ha uno
//! solo, e quanto è sbiadito dice quanto è sottile.

use std::cmp::Reverse;

use crate::crop::double;
use crate::denoise::split;
use crate::graphite;
use crate::hatch::{Crowded, Limits};
use crate::mixture::{Blend, blend};
use crate::palette::Indexed;
use crate::paper::WHITE;

/// Con meno pixel i tratti si toccano e non si distinguono.
const MIN_PIXELS: usize = 60_000;
/// Un pixel sta in un tratto sottile se si stacca tanto, in luminosità, da quelli
/// a due pixel di distanza, da entrambe le parti.
const THIN: f32 = 0.2;
/// Quota minima di questi pixel, e quanti devono essere rispetto a quelli misti:
/// nella grafica piatta i pixel misti sono soprattutto bordi di forme larghe.
const MIN_THIN: f32 = 0.02;
const THIN_SHARE: f32 = 0.5;
/// Distanza da un inchiostro entro cui un pixel non è misto.
const MIXED: f32 = 0.15;

/// Quota dei pixel che un inchiostro copre lontano dai bordi.
const MIN_INK: f32 = 0.003;
/// Su un foglio fotografato la carta è certa: bastano pochi pixel.
const MIN_DRAWN: f32 = 0.0003;
const MAX_INKS: usize = 8;
/// Distanza minima tra due inchiostri, e di un inchiostro dalle miscele di altri
/// due: il JPEG sbiadisce la tinta di una miscela e la fa sembrare un colore.
const APART: f32 = 0.2;
const UNMIXED: f32 = 0.18;

/// In un tratteggio fitto, un colore più scuro di un inchiostro ma della stessa tinta è lo
/// stesso inchiostro, che nei tratti sottili non arriva al pieno.
const SAME_INK: f32 = 0.3;
const SAME_HUE: f32 = 0.08;

/// Scarto massimo tra i canali di un grigio.
const GREY: u8 = 24;
/// Grafite che la sfocatura porta fuori dai pixel accanto al tratto.
const SPREAD: f32 = 1.15;

/// Copertura da cui un pixel dice quanto è scuro un inchiostro.
const NEAR_FULL: f32 = 0.8;
/// Quota di questi pixel più chiara dell'inchiostro pieno.
const FULL: f32 = 0.9;

/// Raggio entro cui si cerca un inchiostro pieno, e scarto di colore che conta
/// la sua mancanza.
const NEARBY: usize = 3;
const MISSING: f32 = 0.2;
/// Distanza da un inchiostro entro cui un pixel basta a sé stesso, e dalla carta
/// oltre cui fa parte di un tratto.
const PURE: f32 = 0.2;
const MARKED: f32 = 0.2;

/// Copertura con cui un pixel prende l'inchiostro. Su una cresta che supera i
/// vicini di `RIDGE` ne basta meno, ancora meno se prosegue un tratto già trovato.
const HALF: f32 = 0.5;
const COVERED: [f32; 2] = [0.25, 0.2];
const RIDGE: [f32; 2] = [0.06, 0.03];
/// Pixel interni da cui ricavare il colore di un inchiostro.
const MIN_INNER: u64 = 50;

type Color = [f32; 3];

fn color(c: [u8; 4]) -> Color {
    let [r, g, b, _] = blend(c);
    [r, g, b]
}

fn sub(a: Color, b: Color) -> Color {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Color, b: Color) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn gap(a: Color, b: Color) -> f32 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// Posizione lungo la retta da `a` a `b`.
fn along(c: Color, a: Color, b: Color) -> f32 {
    let d = sub(b, a);
    dot(sub(c, a), d) / dot(d, d).max(1e-9)
}

/// Distanza dalle miscele di `a` e `b`.
fn off(c: Color, a: Color, b: Color) -> f32 {
    let t = along(c, a, b).clamp(0.0, 1.0);
    gap(c, [0, 1, 2].map(|k| a[k] + t * (b[k] - a[k])))
}

/// Griglia su cui stanno i pixel.
#[derive(Clone, Copy)]
struct Grid {
    width: usize,
    height: usize,
    /// Lato, in pixel, di un pixel della foto.
    scale: usize,
}

impl Grid {
    /// Pixel nel quadrato di raggio `r`.
    fn around(self, i: usize, r: usize) -> impl Iterator<Item = usize> {
        let (x, y) = (i % self.width, i / self.width);
        let columns = x.saturating_sub(r)..(x + r + 1).min(self.width);
        let rows = y.saturating_sub(r)..(y + r + 1).min(self.height);
        rows.flat_map(move |y| columns.clone().map(move |x| y * self.width + x))
    }

    /// Coppie di vicini opposti, nelle quattro direzioni.
    fn across(self, i: usize) -> impl Iterator<Item = [usize; 2]> {
        let (w, h, s) = (self.width, self.height, self.scale);
        let (x, y) = (i % w, i / w);
        let (inner_x, inner_y) = (x >= s && x + s < w, y >= s && y + s < h);
        [
            (s, inner_x),
            (s * w, inner_y),
            (s * (w + 1), inner_x && inner_y),
            (s * w.wrapping_sub(1), inner_x && inner_y),
        ]
        .into_iter()
        .filter(|&(_, inner)| inner)
        .map(move |(step, _)| [i - step, i + step])
    }
}

/// Ridivide una stampa nei suoi inchiostri; `None` se l'immagine non lo è.
/// `flat` è la divisione in zone piatte e `solid` dice quali pixel sono lontani
/// dai bordi.
pub fn divide(
    raw: &[[u8; 4]],
    flat: &Indexed,
    solid: impl Fn(usize) -> bool,
    width: usize,
    height: usize,
) -> Option<Indexed> {
    if raw.len() < MIN_PIXELS || raw.iter().any(|c| c[3] < 255) {
        return None;
    }
    let pixels: Vec<Color> = raw.iter().map(|&c| color(c)).collect();
    let thin = thin(&pixels, width, height) as f32;
    if thin < MIN_THIN * raw.len() as f32 {
        return None;
    }
    let palette = inks(flat, solid, None, false, MIN_INK, MAX_INKS)?;
    let inks: Vec<Color> = palette.iter().map(|&c| color(c)).collect();
    let pure = |c: &&Color| inks.iter().any(|&ink| gap(**c, ink) < MIXED);
    let mixed = pixels.len() - pixels.iter().filter(pure).count();
    if thin < THIN_SHARE * mixed as f32 {
        return None;
    }
    let grid = Grid {
        width,
        height,
        scale: 1,
    };
    Some(draw(raw, &pixels, palette, grid, None))
}

/// Divide negli inchiostri un disegno su carta bianca, senza chiedersi se lo è.
/// `most` è il numero massimo di colori; `None` se c'è solo la carta. Con
/// `crowded`, le zone di tratteggio fitto, la divisione ha lati doppi.
pub fn separate(
    raw: &[[u8; 4]],
    flat: &Indexed,
    solid: impl Fn(usize) -> bool,
    width: usize,
    height: usize,
    most: Option<usize>,
    crowded: Option<Crowded>,
) -> Option<(Indexed, usize)> {
    let most = most.map_or(MAX_INKS, |most| most.clamp(2, MAX_INKS));
    let mut palette = inks(flat, solid, Some(WHITE), crowded.is_some(), MIN_DRAWN, most)?;
    if crowded.is_some() {
        deepen(raw, &mut palette);
    }
    if crowded.is_none()
        && let Some(print) = pencil(raw, &palette, width, height)
    {
        return Some(print);
    }
    let scale = if crowded.is_some() { 2 } else { 1 };
    let doubled = crowded.is_some().then(|| {
        let raw: Vec<_> = raw.iter().map(|c| c.map(f32::from)).collect();
        let round = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        let big = double(&raw, width, height);
        big.iter().map(|c| c.map(round)).collect::<Vec<_>>()
    });
    let raw = doubled.as_deref().unwrap_or(raw);
    let pixels: Vec<Color> = raw.iter().map(|&c| color(c)).collect();
    let grid = Grid {
        width: width * scale,
        height: height * scale,
        scale,
    };
    let crowded = crowded.map(Crowded::doubled);
    let mut print = draw(raw, &pixels, palette, grid, crowded.as_ref());
    print.palette[0] = WHITE;
    Some((print, scale))
}

/// Un disegno a matita, in un solo grigio; `None` se non lo è.
fn pencil(
    raw: &[[u8; 4]],
    inks: &[[u8; 4]],
    width: usize,
    height: usize,
) -> Option<(Indexed, usize)> {
    let grey = |c: &[u8; 4]| c[..3].iter().max().unwrap() - c[..3].iter().min().unwrap() <= GREY;
    if !inks[1..].iter().all(grey) {
        return None;
    }
    let light = |c: &[u8; 4]| dot(color(*c), [1.0, 0.0, 0.0]);
    let dark: Vec<f32> = raw.iter().map(|c| 1.0 - light(c)).collect();
    let (share, scale) = graphite::strokes(&dark, width)?;
    let grid = Grid {
        width,
        height,
        scale,
    };
    let pairs = vec![[0, 1]; share.len()];
    let pixels = decide(|j, _| share[j], &pairs, grid, None);
    let grey = |dark: f32| {
        let level = ((1.0 - dark).clamp(0.0, 1.0) * 255.0).round() as u8;
        [level, level, level, 255]
    };
    // La grafite di un tratto sfocato è tutta quella che gli sta addosso.
    let (mut total, mut area) = (0.0, 0u32);
    for (i, d) in dark.iter().enumerate() {
        area += u32::from(pixels[i]);
        if grid.around(i, scale).any(|j| pixels[j] == 1) {
            total += f64::from(*d);
        }
    }
    let palette = vec![
        WHITE,
        grey((total / f64::from(area.max(1))) as f32 * SPREAD),
    ];
    Some((Indexed { palette, pixels }, 1))
}

fn draw(
    raw: &[[u8; 4]],
    pixels: &[Color],
    palette: Vec<[u8; 4]>,
    grid: Grid,
    crowded: Option<&Crowded>,
) -> Indexed {
    let inks: Vec<Color> = palette.iter().map(|&c| color(c)).collect();
    let mut pairs = pair(pixels, &inks, grid);
    share_strokes(pixels, &inks, &mut pairs, grid);
    let pixels = cover(pixels, &inks, &pairs, grid, crowded);
    let palette = if crowded.is_some() {
        palette
    } else {
        inner_colors(raw, palette, &pixels, grid)
    };
    Indexed { palette, pixels }
}

/// Pixel nei tratti sottili.
fn thin(pixels: &[Color], w: usize, h: usize) -> usize {
    let light: Vec<f32> = pixels
        .iter()
        .map(|&c| dot(c, [0.299, 0.587, 0.114]))
        .collect();
    let stands_out = |i: usize, step: usize| {
        let (own, a, b) = (light[i], light[i - step], light[i + step]);
        (own - a.max(b)).max(a.min(b) - own) > THIN
    };
    (2..h.saturating_sub(2))
        .flat_map(|y| (2..w.saturating_sub(2)).map(move |x| y * w + x))
        .filter(|&i| stands_out(i, 2) || stands_out(i, 2 * w))
        .count()
}

/// Inchiostri, dal più esteso, che è la carta. Con `merge_deeper` un nero più pieno
/// di uno già trovato lo sostituisce.
fn inks(
    flat: &Indexed,
    solid: impl Fn(usize) -> bool,
    paper: Option<[u8; 4]>,
    merge_deeper: bool,
    least: f32,
    most: usize,
) -> Option<Vec<[u8; 4]>> {
    let mut counts = vec![0u32; flat.palette.len()];
    for (i, &c) in flat.pixels.iter().enumerate() {
        counts[usize::from(c)] += u32::from(solid(i));
    }
    let mut order: Vec<usize> = (0..counts.len()).collect();
    order.sort_by_key(|&i| (Reverse(counts[i]), i));
    let least = least * flat.pixels.len() as f32;
    let mut inks: Vec<[u8; 4]> = paper.into_iter().collect();
    for i in order.into_iter().filter(|&i| counts[i] as f32 >= least) {
        let c = color(flat.palette[i]);
        if merge_deeper {
            let paper = color(inks[0]);
            let deeper = |ink: Color| {
                let t = along(c, paper, ink);
                let full = [0, 1, 2].map(|k| paper[k] + t * (ink[k] - paper[k]));
                t > 1.0 && gap(c, full) < SAME_HUE && gap(c, ink) < SAME_INK
            };
            if let Some(ink) = inks[1..].iter_mut().find(|ink| deeper(color(**ink))) {
                *ink = flat.palette[i];
                continue;
            }
        }
        let found = inks.iter().map(|&ink| color(ink));
        let known = found.clone().any(|ink| gap(ink, c) < APART)
            || found.clone().enumerate().any(|(n, a)| {
                let mut before = found.clone().take(n);
                before.any(|b| off(c, a, b) < UNMIXED)
            });
        if !known {
            inks.push(flat.palette[i]);
        }
    }
    if paper.is_some() {
        inks.truncate(most);
    }
    (2..=most).contains(&inks.len()).then_some(inks)
}

/// Porta gli inchiostri al pieno: in un tratteggio il colore trovato è la media
/// con la carta che si vede tra i tratti.
fn deepen(raw: &[[u8; 4]], palette: &mut [[u8; 4]]) {
    let inks: Vec<Color> = palette.iter().map(|&c| color(c)).collect();
    let mut depths = vec![Vec::new(); inks.len()];
    for c in raw.iter().map(|&c| color(c)) {
        let nearest = (0..inks.len()).min_by(|&a, &b| gap(c, inks[a]).total_cmp(&gap(c, inks[b])));
        let Some(n) = nearest.filter(|&n| n > 0) else {
            continue;
        };
        let depth = along(c, inks[0], inks[n]);
        if depth > NEAR_FULL {
            depths[n].push(depth);
        }
    }
    for (n, depths) in depths.iter_mut().enumerate() {
        if depths.is_empty() {
            continue;
        }
        let at = (depths.len() as f32 * FULL) as usize;
        let full = depths.select_nth_unstable_by(at, f32::total_cmp).1.max(1.0);
        for k in 0..3 {
            let [paper, ink] = [palette[0], palette[n]].map(|c| f32::from(c[k]));
            palette[n][k] = (paper + full * (ink - paper)).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// I due inchiostri, in ordine di estensione, che spiegano meglio ogni pixel.
fn pair(pixels: &[Color], inks: &[Color], grid: Grid) -> Vec<[u8; 2]> {
    // La tinta sfuma più della luminosità: il confronto è sui colori sfocati, che
    // restano miscele degli stessi inchiostri.
    let soft = soften(pixels, grid);
    let present = present(pixels, inks, grid);
    let choice = |(c, present): (&Color, &u8)| {
        let missing = |n: usize| if present >> n & 1 == 0 { MISSING } else { 0.0 };
        let mut best = (f32::INFINITY, [0, 1]);
        for b in 1..inks.len() {
            for a in 0..b {
                let error = off(*c, inks[a], inks[b]).powi(2) + (missing(a) + missing(b)).powi(2);
                if error < best.0 {
                    best = (error, [a as u8, b as u8]);
                }
            }
        }
        best.1
    };
    soft.iter().zip(&present).map(choice).collect()
}

/// Media pesata su cinque pixel per lato.
fn soften(pixels: &[Color], Grid { width, height, .. }: Grid) -> Vec<Color> {
    let pass = |from: &[Color], step: usize, place: &dyn Fn(usize) -> (usize, usize)| {
        let mix = |i: usize| {
            let (at, count) = place(i);
            let mut sum = [0.0; 3];
            for (k, weight) in [1.0, 2.0, 3.0, 2.0, 1.0].into_iter().enumerate() {
                let to = (at + k).saturating_sub(2).min(count - 1);
                let c = from[i + to * step - at * step];
                (0..3).for_each(|n| sum[n] += c[n] * weight / 9.0);
            }
            sum
        };
        (0..from.len()).map(mix).collect::<Vec<_>>()
    };
    let rows = pass(pixels, 1, &|i| (i % width, width));
    pass(&rows, width, &|i| (i / width, height))
}

/// Inchiostri pieni nei dintorni di ogni pixel, un bit ciascuno.
fn present(pixels: &[Color], inks: &[Color], grid: Grid) -> Vec<u8> {
    let bits = |c: &Color| {
        let near = |&(_, ink): &(usize, &Color)| gap(*c, *ink) < MIXED;
        let found = inks.iter().enumerate().filter(near);
        found.fold(0, |bits, (n, _)| bits | 1 << n)
    };
    let own: Vec<u8> = pixels.iter().map(bits).collect();
    let (w, h) = (grid.width, grid.height);
    let gather = |from: &[u8], i: usize, at: usize, count: usize, step: usize| {
        let (low, high) = (at.saturating_sub(NEARBY), (at + NEARBY).min(count - 1));
        (low..=high).fold(0, |bits, k| bits | from[i + k * step - at * step])
    };
    let rows: Vec<u8> = (0..own.len())
        .map(|i| gather(&own, i, i % w, w, 1))
        .collect();
    (0..own.len())
        .map(|i| gather(&rows, i, i / w, h, w))
        .collect()
}

/// Dà a ogni tratto sottile sulla carta un solo inchiostro: quello nella cui
/// direzione si sposta, in tutto, il suo colore e quello dei pixel accanto.
fn share_strokes(pixels: &[Color], inks: &[Color], pairs: &mut [[u8; 2]], grid: Grid) {
    let paper = inks[0];
    let pure: Vec<bool> = pixels
        .iter()
        .map(|&c| inks[1..].iter().any(|&ink| gap(c, ink) < PURE))
        .collect();
    let stroke: Vec<bool> = (0..pixels.len())
        .map(|i| {
            pairs[i][0] == 0
                && gap(pixels[i], paper) > MARKED
                && !grid.around(i, 1).any(|j| pure[j])
        })
        .collect();
    // Ultimo tratto che ha contato ogni pixel: quelli accanto valgono per più tratti.
    let mut counted = vec![usize::MAX; pixels.len()];
    for start in 0..pixels.len() {
        if !stroke[start] || counted[start] != usize::MAX {
            continue;
        }
        counted[start] = start;
        let mut members = vec![start];
        let mut beside = Vec::new();
        let mut next = 0;
        while let Some(&i) = members.get(next) {
            next += 1;
            for j in grid.around(i, 1) {
                if counted[j] == start || pure[j] || pairs[j][0] != 0 {
                    continue;
                }
                counted[j] = start;
                if stroke[j] {
                    members.push(j);
                } else {
                    beside.push(j);
                }
            }
        }
        members.append(&mut beside);
        let mut shift = [0.0; 3];
        for &i in &members {
            let d = sub(pixels[i], paper);
            (0..3).for_each(|k| shift[k] += d[k]);
        }
        let likeness = |n: usize| {
            let d = sub(inks[n], paper);
            dot(shift, d) / dot(d, d).sqrt()
        };
        let ink = (1..inks.len())
            .max_by(|&a, &b| likeness(a).total_cmp(&likeness(b)).then(b.cmp(&a)))
            .unwrap_or(1);
        for i in members {
            pairs[i] = [0, ink as u8];
        }
    }
}

/// Inchiostro di ogni pixel, secondo la copertura e le creste.
fn cover(
    pixels: &[Color],
    inks: &[Color],
    pairs: &[[u8; 2]],
    grid: Grid,
    crowded: Option<&Crowded>,
) -> Vec<u16> {
    let weigh = |c: &Color| {
        let [y, b, r, _] = split(&[c[0], c[1], c[2], 1.0] as &Blend);
        [y, b, r]
    };
    let weighed: Vec<Color> = pixels.iter().map(weigh).collect();
    let inks: Vec<Color> = inks.iter().map(weigh).collect();
    let limits = crowded.map(|crowded| {
        let share = |(&c, &[a, b]): (&Color, &[u8; 2])| {
            (a == 0).then(|| along(c, inks[0], inks[usize::from(b)]))
        };
        let share: Vec<_> = weighed.iter().zip(pairs).map(share).collect();
        crowded.limits(grid.width, &share)
    });
    let share =
        |j: usize, [a, b]: [u8; 2]| along(weighed[j], inks[usize::from(a)], inks[usize::from(b)]);
    decide(share, pairs, grid, limits.as_ref())
}

/// Inchiostro di ogni pixel, data la sua copertura tra i due possibili.
fn decide(
    share_of: impl Fn(usize, [u8; 2]) -> f32,
    pairs: &[[u8; 2]],
    grid: Grid,
    limits: Option<&Limits>,
) -> Vec<u16> {
    let mut out = Vec::with_capacity(pairs.len());
    // Pixel che passano all'altro inchiostro se proseguono un tratto.
    let mut weak = vec![false; pairs.len()];
    let mut queue = Vec::new();
    for (i, &[a, b]) in pairs.iter().enumerate() {
        let share = |j: usize| share_of(j, [a, b]);
        let own = share(i);
        let limit = limits.filter(|_| a == 0).and_then(|l| l.at(i));
        if let Some(limit) = limit {
            out.push(u16::from(if own >= limit { b } else { a }));
            continue;
        }
        let over = own >= HALF;
        // Una fessura chiara in un tratto scuro vale quanto un tratto chiaro.
        let covered = if over { 1.0 - own } else { own };
        let mut ridge = f32::NEG_INFINITY;
        if covered > COVERED[1] {
            for near in grid.across(i) {
                let [p, q] = near.map(share);
                ridge = ridge.max(if over { p.min(q) - own } else { own - p.max(q) });
            }
        }
        let strong = ridge > RIDGE[0] && covered > COVERED[0];
        weak[i] = !strong && ridge > RIDGE[1];
        if strong {
            queue.push(i);
        }
        out.push(u16::from(if over == strong { a } else { b }));
    }
    while let Some(i) = queue.pop() {
        for j in grid.around(i, 1) {
            let [a, b] = pairs[j].map(u16::from);
            let other = if out[j] == a { b } else { a };
            if weak[j] && other == out[i] {
                weak[j] = false;
                out[j] = other;
                queue.push(j);
            }
        }
    }
    out
}

/// Colore medio dei pixel circondati dal proprio inchiostro.
fn inner_colors(
    raw: &[[u8; 4]],
    mut palette: Vec<[u8; 4]>,
    pixels: &[u16],
    grid: Grid,
) -> Vec<[u8; 4]> {
    let mut sums = vec![([0u64; 3], 0u64); palette.len()];
    for (i, &ink) in pixels.iter().enumerate() {
        if grid.around(i, grid.scale).all(|j| pixels[j] == ink) {
            let (sum, count) = &mut sums[usize::from(ink)];
            (0..3).for_each(|k| sum[k] += u64::from(raw[i][k]));
            *count += 1;
        }
    }
    for (color, (sum, count)) in palette.iter_mut().zip(sums) {
        if count >= MIN_INNER {
            (0..3).for_each(|k| color[k] = ((sum[k] + count / 2) / count) as u8);
        }
    }
    palette
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 320;
    const HEIGHT: usize = 200;
    const PAPER: [u8; 4] = [250, 240, 220, 255];
    const BLUE: [u8; 4] = [30, 40, 70, 255];
    const RED: [u8; 4] = [180, 60, 50, 255];

    fn mix(ink: [u8; 4], share: f32) -> [u8; 4] {
        std::array::from_fn(|k| {
            let [a, b] = [PAPER, ink].map(|c| f32::from(c[k]));
            (a + share * (b - a)).round() as u8
        })
    }

    /// Una fascia piena per inchiostro e, sotto, righe alte un pixel: blu a
    /// sinistra, rosse a destra, con la copertura data per ogni colonna.
    fn lines(share: impl Fn(usize) -> f32) -> Vec<[u8; 4]> {
        (0..WIDTH * HEIGHT)
            .map(|i| {
                let (x, y) = (i % WIDTH, i / WIDTH);
                let ink = if x < WIDTH / 2 { BLUE } else { RED };
                let far = (10..WIDTH / 2 - 10).contains(&(x % (WIDTH / 2)));
                match y {
                    5..25 if far => ink,
                    40..190 if far && y % 6 == 0 => mix(ink, share(x)),
                    _ => PAPER,
                }
            })
            .collect()
    }

    fn divided(raw: &[[u8; 4]]) -> Option<Indexed> {
        let index = |c: &[u8; 4]| [PAPER, BLUE, RED].iter().position(|ink| ink == c);
        let flat = Indexed {
            palette: vec![PAPER, BLUE, RED],
            pixels: raw.iter().map(|c| index(c).unwrap_or(0) as u16).collect(),
        };
        divide(raw, &flat, |i| index(&raw[i]).is_some(), WIDTH, HEIGHT)
    }

    #[test]
    fn faded_lines_keep_one_full_ink() {
        // Lungo ogni riga la copertura cambia, e in parte è sotto la metà.
        let raw = lines(|x| [0.7, 0.4, 0.3, 0.45][x / 10 % 4]);
        let print = divided(&raw).unwrap();
        assert_eq!(print.palette, [PAPER, BLUE, RED]);
        for (i, &ink) in print.pixels.iter().enumerate() {
            let expected = match raw[i] {
                PAPER => 0,
                _ if i % WIDTH < WIDTH / 2 => 1,
                _ => 2,
            };
            assert_eq!(ink, expected, "{},{}", i % WIDTH, i / WIDTH);
        }
    }

    #[test]
    fn other_images_are_not_prints() {
        let raw = lines(|_| 0.6);
        assert!(divided(&raw).is_some());
        // Senza tratti sottili.
        assert!(divided(&lines(|_| 0.0)).is_none());
        // Con molti pixel misti fuori dai tratti.
        let mut soft = raw.clone();
        soft[100 * WIDTH..150 * WIDTH].fill(mix(BLUE, 0.5));
        assert!(divided(&soft).is_none());
        // Con la trasparenza.
        let mut clear = raw;
        clear[0] = [0; 4];
        assert!(divided(&clear).is_none());
    }
}
