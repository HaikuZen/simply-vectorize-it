//! Foto di un disegno su carta: toglie la luce e ciò che sta attorno al foglio.
//!
//! La carta cambia piano, perché cambia solo la luce; i tratti e il tavolo
//! cambiano di colpo. Si stima quindi la luce dove c'è carta, la si prolunga sotto
//! il disegno e si divide: resta il colore dell'inchiostro su un foglio bianco.

use crate::RgbaImage;
use crate::hatch::Crowded;

pub const WHITE: [u8; 4] = [255; 4];

/// Lato dei blocchi su cui si stima la luce, e quanti almeno per lato.
pub const BLOCK: usize = 8;
const MIN_BLOCKS: usize = 16;
/// Cambiamento massimo tra due blocchi vicini di carta, in proporzione.
const STEP: f32 = 0.06;
/// Tra due blocchi che cambiano più di così c'è il bordo di un'ombra netta.
const SHARP: f32 = 0.12;
/// Un pezzo di foglio in ombra: quota minima dell'immagine, luce minima rispetto
/// al resto e somiglianza minima della tinta.
const MIN_SHADOW: f32 = 0.005;
const DARKEST: f32 = 0.35;
const SAME_TINT: f32 = 0.85;
/// Un blocco staccato dal resto è carta se si scosta così poco dalla luce stimata.
const ALIKE: f32 = 0.1;
/// Un blocco più scuro di così rispetto ai vicini contiene tratti.
const DIMMED: f32 = 0.97;
/// Raggio, in blocchi, della media che rende la luce graduale.
const SPREAD: usize = 2;
/// Quota minima dell'immagine occupata dalla carta.
const MIN_PAPER: f32 = 0.1;
/// Quota minima di blocchi senza tratteggio fitto per ricavarne la luce.
const MIN_KNOWN: f32 = 0.05;
/// Margine tolto lungo il bordo del foglio, in blocchi.
const MARGIN: f32 = 0.75;
/// Da quante volte la grana in giù la carta è bianca, e al massimo di quanto.
const GRAIN: f32 = 2.5;
const MAX_GRAIN: f32 = 0.15;

type Color = [f32; 3];

fn sum(c: Color) -> f32 {
    c[0] + c[1] + c[2]
}

/// Rapporto tra due colori, nel canale in cui è più lontano da uno.
fn change(a: Color, b: Color) -> f32 {
    (0..3)
        .map(|k| (a[k] - b[k]).abs() / a[k].max(b[k]).max(1.0))
        .fold(0.0, f32::max)
}

/// Griglia di blocchi.
pub struct Blocks {
    pub side: usize,
    pub columns: usize,
    pub rows: usize,
    colors: Vec<Color>,
}

impl Blocks {
    /// Colore della metà più chiara di ogni blocco: tra i tratti si vede la carta.
    pub fn new(raw: &[[u8; 4]], width: usize, height: usize) -> Self {
        let side = (width.min(height) / MIN_BLOCKS).clamp(1, BLOCK);
        let (columns, rows) = (width.div_ceil(side), height.div_ceil(side));
        let mut colors = Vec::with_capacity(columns * rows);
        let mut inside: Vec<[u8; 4]> = Vec::with_capacity(side * side);
        for top in (0..height).step_by(side) {
            for left in (0..width).step_by(side) {
                inside.clear();
                for y in top..(top + side).min(height) {
                    let row = y * width;
                    inside.extend(&raw[row + left..row + (left + side).min(width)]);
                }
                let dark = |c: &[u8; 4]| u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2]);
                let half = inside.len() / 2;
                inside.select_nth_unstable_by_key(half, |c| (dark(c), *c));
                let bright = &inside[half..];
                let mean = |k: usize| {
                    let total: u32 = bright.iter().map(|c| u32::from(c[k])).sum();
                    total as f32 / bright.len() as f32
                };
                colors.push([mean(0), mean(1), mean(2)]);
            }
        }
        Self {
            side,
            columns,
            rows,
            colors,
        }
    }

    fn near(&self, i: usize, reach: usize) -> impl Iterator<Item = usize> + use<> {
        let (x, y, columns) = (i % self.columns, i / self.columns, self.columns);
        let across = x.saturating_sub(reach)..(x + reach + 1).min(columns);
        let down = y.saturating_sub(reach)..(y + reach + 1).min(self.rows);
        down.flat_map(move |y| across.clone().map(move |x| y * columns + x))
    }

    /// Zona più grande e chiara in cui il colore cambia piano, con quelle che ne
    /// sono la parte in ombra.
    pub fn paper(&self) -> Option<Vec<bool>> {
        self.papers(1).pop()
    }

    /// Le zone che possono essere carta, al più `most`, dalla più probabile.
    pub fn papers(&self, most: usize) -> Vec<Vec<bool>> {
        let count = self.colors.len();
        let mut zone = vec![usize::MAX; count];
        let mut best: Vec<(f32, usize, Color)> = Vec::new();
        let mut zones = Vec::new();
        for start in 0..count {
            if zone[start] != usize::MAX {
                continue;
            }
            zone[start] = start;
            let (mut stack, mut size, mut total) = (vec![start], 0, [0.0; 3]);
            while let Some(i) = stack.pop() {
                size += 1;
                (0..3).for_each(|k| total[k] += self.colors[i][k]);
                let (x, y) = (i % self.columns, i / self.columns);
                let sides = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < self.columns).then(|| i + 1),
                    (y > 0).then(|| i - self.columns),
                    (y + 1 < self.rows).then(|| i + self.columns),
                ];
                for j in sides.into_iter().flatten() {
                    if zone[j] == usize::MAX && change(self.colors[i], self.colors[j]) < STEP {
                        zone[j] = start;
                        stack.push(j);
                    }
                }
            }
            // Un tavolo può essere più grande del foglio, ma è più scuro.
            let score = sum(total) * sum(total) / size as f32;
            let color = total.map(|c| c / size as f32);
            zones.push((start, size, color));
            if size as f32 >= MIN_PAPER * count as f32 {
                best.push((score, start, color));
            }
        }
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        best.truncate(most);
        let whole = |&(_, chosen, paper): &_| self.with_shadows(&zone, &zones, chosen, paper);
        best.iter().map(whole).collect()
    }

    /// Una zona di carta con i suoi pezzi in ombra. `zone` dà la zona di ogni
    /// blocco, `zones` nome, estensione e colore di ciascuna.
    fn with_shadows(
        &self,
        zone: &[usize],
        zones: &[(usize, usize, Color)],
        chosen: usize,
        paper: Color,
    ) -> Vec<bool> {
        let count = self.colors.len();
        let mut found: Vec<bool> = zone.iter().map(|&z| z == chosen).collect();
        // Un'ombra netta stacca un pezzo di foglio: ha la stessa tinta, e a
        // differenza di una zona grigia del disegno arriva da fuori.
        let hull = outline(self, &found);
        let inside = |i: usize| {
            let point = [i % self.columns, i / self.columns].map(|v| v as f32);
            on_sheet(&hull, [f32::INFINITY; 2], point, 0.0)
        };
        let shadows: Vec<usize> = zones
            .iter()
            .filter(|&&(start, size, color)| {
                let share = [0, 1, 2].map(|k| color[k] / paper[k].max(1.0));
                let (low, high) = (
                    share.into_iter().fold(f32::INFINITY, f32::min),
                    share.into_iter().fold(0.0, f32::max),
                );
                let members = || (0..count).filter(|&i| zone[i] == start);
                size as f32 >= MIN_SHADOW * count as f32
                    && low >= DARKEST
                    && low > SAME_TINT * high
                    && members().filter(|&i| !inside(i)).count() * 2 > size
                    && members().any(|i| self.near(i, 2).any(|j| zone[j] == chosen))
            })
            .map(|z| z.0)
            .collect();
        for (found, zone) in found.iter_mut().zip(zone) {
            *found |= shadows.contains(zone);
        }
        found
    }

    /// Luce su ogni blocco, anche dove la carta non si vede.
    fn light(&self, paper: &mut [bool]) -> Vec<Color> {
        // I blocchi pieni di tratti fitti sono più scuri della carta che hanno
        // attorno: la luce viene dagli altri.
        let first = self.spread(paper);
        let clear: Vec<bool> = (0..paper.len())
            .map(|i| paper[i] && sum(self.colors[i]) > DIMMED * sum(first[i]))
            .collect();
        let light = self.spread(&clear);
        let mut wider = clear;
        for (i, wide) in wider.iter_mut().enumerate() {
            let alike = change(self.colors[i], light[i]) < ALIKE;
            paper[i] |= alike;
            *wide |= alike && sum(self.colors[i]) > DIMMED * sum(light[i]);
        }
        self.spread(&wider)
    }

    /// In una grande zona fitta la carta non si vede mai pulita: la luce viene da
    /// fuori, e quei blocchi non contano più come carta.
    fn light_beside(
        &self,
        crowded: &Crowded,
        paper: &mut [bool],
        light: &mut [Color],
        width: usize,
        height: usize,
    ) {
        let middle = |at: usize, size: usize| (at * self.side + self.side / 2).min(size - 1);
        let known: Vec<bool> = (0..paper.len())
            .map(|i| {
                let x = middle(i % self.columns, width);
                let y = middle(i / self.columns, height);
                paper[i] && !crowded.at(x, y)
            })
            .collect();
        let count = known.iter().filter(|&&k| k).count();
        if (count as f32) < MIN_KNOWN * known.len() as f32 {
            return;
        }
        for (light, outer) in light.iter_mut().zip(self.spread(&known)) {
            if sum(outer) > sum(*light) {
                *light = outer;
            }
        }
        paper.copy_from_slice(&known);
    }

    /// Media dei blocchi noti vicini; dove non ce ne sono, di quelli più lontani.
    fn spread(&self, known: &[bool]) -> Vec<Color> {
        let base = (0..known.len())
            .map(|i| {
                let on = f32::from(u8::from(known[i]));
                let [r, g, b] = self.colors[i].map(|c| c * on);
                [r, g, b, on]
            })
            .collect();
        let filled = fill(base, self.columns, self.rows);
        (0..known.len())
            .map(|i| {
                let (mut total, mut count) = ([0.0; 3], 0.0);
                // Il bordo di un'ombra netta resta netto.
                let alike = |&j: &usize| change(filled[i], filled[j]) < SHARP;
                for j in self.near(i, SPREAD).filter(alike) {
                    (0..3).for_each(|k| total[k] += filled[j][k]);
                    count += 1.0;
                }
                total.map(|c| c / count)
            })
            .collect()
    }
}

/// Riempie i blocchi senza peso con la media pesata di zone via via più grandi.
fn fill(cells: Vec<[f32; 4]>, columns: usize, rows: usize) -> Vec<Color> {
    let divide = |c: &[f32; 4]| [c[0] / c[3], c[1] / c[3], c[2] / c[3]];
    if cells.len() == 1 || cells.iter().all(|c| c[3] > 0.0) {
        return cells.iter().map(divide).collect();
    }
    let (wide, high) = (columns.div_ceil(2), rows.div_ceil(2));
    let mut coarse = vec![[0.0; 4]; wide * high];
    for (i, cell) in cells.iter().enumerate() {
        let to = &mut coarse[i / columns / 2 * wide + i % columns / 2];
        (0..4).for_each(|k| to[k] += cell[k]);
    }
    let coarse = fill(coarse, wide, high);
    let at = |x: usize, y: usize| coarse[y * wide + x];
    // Tra un blocco grande e l'altro il passaggio è graduale.
    let place = |i: usize, count: usize| {
        let low = (i.max(1) - 1) / 2;
        let share = if i == 0 {
            0.0
        } else {
            0.25 + 0.5 * (1 - i % 2) as f32
        };
        (low, (low + 1).min(count - 1), share)
    };
    let blended = |i: usize| {
        let (x0, x1, tx) = place(i % columns, wide);
        let (y0, y1, ty) = place(i / columns, high);
        [0, 1, 2].map(|k| {
            let row = |y| at(x0, y)[k] * (1.0 - tx) + at(x1, y)[k] * tx;
            row(y0) * (1.0 - ty) + row(y1) * ty
        })
    };
    let cell = |(i, c): (usize, &[f32; 4])| if c[3] > 0.0 { divide(c) } else { blended(i) };
    cells.iter().enumerate().map(cell).collect()
}

/// Contorno convesso, in senso antiorario, dei blocchi di carta con quasi solo
/// carta attorno.
pub fn outline(blocks: &Blocks, paper: &[bool]) -> Vec<[f32; 2]> {
    let mut points: Vec<[i64; 2]> = (0..paper.len())
        .filter(|&i| {
            let around = blocks.near(i, 1);
            paper[i] && around.filter(|&j| !paper[j]).count() <= 3
        })
        .map(|i| [(i % blocks.columns) as i64, (i / blocks.columns) as i64])
        .collect();
    points.sort_unstable();
    let turn = |a: [i64; 2], b: [i64; 2], c: [i64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut hull: Vec<[i64; 2]> = Vec::new();
    for backwards in [false, true] {
        let start = hull.len();
        let mut add = |p: [i64; 2]| {
            while hull.len() >= start + 2
                && turn(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0
            {
                hull.pop();
            }
            hull.push(p);
        };
        if backwards {
            points.iter().rev().for_each(|&p| add(p));
        } else {
            points.iter().for_each(|&p| add(p));
        }
        hull.pop();
    }
    hull.iter().map(|p| [p[0] as f32, p[1] as f32]).collect()
}

/// Dice se un punto, in blocchi, sta sul foglio, a una certa distanza dal bordo.
fn on_sheet(hull: &[[f32; 2]], last: [f32; 2], point: [f32; 2], margin: f32) -> bool {
    // Dove il foglio esce dall'immagine non c'è nessun bordo.
    let p = [0, 1].map(|k| point[k].clamp(0.0, last[k]));
    (0..hull.len()).all(|i| {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let cut = |k: usize| a[k] == b[k] && (a[k] == 0.0 || a[k] == last[k]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let length = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let inside = d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0]);
        inside
            >= if cut(0) || cut(1) {
                0.0
            } else {
                margin * length
            }
    })
}

/// I pixel su bianco: la trasparenza vale come carta.
pub fn flatten(image: &RgbaImage) -> Vec<[u8; 4]> {
    let over = |c: &[u8; 4]| {
        let rest = 255 - u32::from(c[3]);
        let on = |v: u8| ((u32::from(v) * u32::from(c[3]) + 127) / 255 + rest) as u8;
        [on(c[0]), on(c[1]), on(c[2]), 255]
    };
    image.pixels.as_chunks::<4>().0.iter().map(over).collect()
}

/// Il disegno su un foglio bianco, senza luce né tavolo. `None` se la carta non
/// si trova.
pub fn clean(image: &RgbaImage) -> Option<(Vec<[u8; 4]>, Option<Crowded>)> {
    let (width, height) = (image.width as usize, image.height as usize);
    let raw = flatten(image);
    let blocks = Blocks::new(&raw, width, height);
    let mut paper = blocks.paper()?;
    let mut light = blocks.light(&mut paper);
    let hull = outline(&blocks, &paper);
    let (columns, side) = (blocks.columns, blocks.side);
    let crowded = {
        let under = |i: usize| sum(light[i / width / side * columns + i % width / side]).max(1.0);
        let share = |(i, c): (usize, &[u8; 4])| {
            let [r, g, b, _] = c.map(f32::from);
            ((r + g + b) / under(i)).min(1.0)
        };
        let shares: Vec<f32> = raw.iter().enumerate().map(share).collect();
        Crowded::find(&shares, width, height)
    };
    if let Some(crowded) = &crowded {
        blocks.light_beside(crowded, &mut paper, &mut light, width, height);
    }
    let last = [columns - 1, blocks.rows - 1];

    // Ogni pixel in rapporto alla luce, graduale tra il centro di un blocco e l'altro.
    let place = |i: usize, k: usize| {
        let at = (i as f32 + 0.5) / side as f32 - 0.5;
        let low = at.max(0.0) as usize;
        (low, (low + 1).min(last[k]), (at - low as f32).max(0.0))
    };
    let mut seen: Vec<Color> = Vec::with_capacity(raw.len());
    for y in 0..height {
        let (y0, y1, ty) = place(y, 1);
        for x in 0..width {
            let (x0, x1, tx) = place(x, 0);
            let c = raw[y * width + x];
            let near =
                [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| light[y * columns + x]);
            let under = |light: Color| [0, 1, 2].map(|k| f32::from(c[k]) / light[k].max(1.0));
            if near[1..].iter().any(|&l| change(near[0], l) > SHARP) {
                // Sul bordo di un'ombra netta vale la luce che più somiglia al pixel.
                let gap = |c: &Color| (sum(*c) - 3.0).abs();
                let best = near
                    .map(under)
                    .into_iter()
                    .min_by(|a, b| gap(a).total_cmp(&gap(b)));
                seen.extend(best);
                continue;
            }
            seen.push(under([0, 1, 2].map(|k| {
                let [a, b, c, d] = near.map(|l| l[k]);
                (a * (1.0 - tx) + b * tx) * (1.0 - ty) + (c * (1.0 - tx) + d * tx) * ty
            })));
        }
    }

    // La grana: scarto tipico dei pixel nei blocchi di sola carta.
    let on_paper = |i: usize| paper[i / width / side * columns + i % width / side];
    let mut gaps: Vec<f32> = (0..seen.len())
        .filter(|&i| on_paper(i))
        .map(|i| (1.0 - sum(seen[i]) / 3.0).abs())
        .collect();
    let middle = gaps.len() / 2;
    let typical = *gaps.select_nth_unstable_by(middle, f32::total_cmp).1;
    let white = 1.0 - (1.5 * GRAIN * typical).min(MAX_GRAIN);

    let hull = (hull.len() >= 3).then_some(hull);
    let limits = last.map(|n| n as f32);
    let level = |(i, c): (usize, &Color)| {
        let at = |v: usize| (v as f32 + 0.5) / side as f32 - 0.5;
        let point = [at(i % width), at(i / width)];
        if hull
            .as_ref()
            .is_some_and(|hull| !on_sheet(hull, limits, point, MARGIN))
        {
            return WHITE;
        }
        let [r, g, b] = c.map(|v| (v / white * 255.0).round().min(255.0) as u8);
        [r, g, b, 255]
    };
    let pixels = seen.iter().enumerate().map(level).collect();
    Some((pixels, crowded))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;

    const WIDTH: usize = 240;
    const HEIGHT: usize = 200;
    const TABLE: [f32; 3] = [130.0, 90.0, 50.0];
    const PAPER: [f32; 3] = [235.0, 232.0, 225.0];
    const INK: [f32; 3] = [40.0, 60.0, 140.0];

    fn photo(
        color: impl Fn(usize, usize) -> [f32; 3],
        light: impl Fn(usize, usize) -> f32,
    ) -> RgbaImage {
        let pixels = (0..WIDTH * HEIGHT).flat_map(|i| {
            let (x, y) = (i % WIDTH, i / WIDTH);
            let [r, g, b] = color(x, y).map(|c| (c * light(x, y)).round() as u8);
            [r, g, b, 255]
        });
        let (width, height) = (WIDTH as u32, HEIGHT as u32);
        RgbaImage::new(width, height, pixels.collect(), &Limits::default()).unwrap()
    }

    fn on_table(x: usize, y: usize) -> bool {
        !(20..220).contains(&x) || !(20..180).contains(&y)
    }

    fn drawing(x: usize, y: usize) -> [f32; 3] {
        if on_table(x, y) {
            TABLE
        } else if (60..120).contains(&x) && (60..120).contains(&y)
            || (140..200).contains(&x) && y == 150
        {
            INK
        } else {
            PAPER
        }
    }

    /// Ogni pixel, lontano dal margine del foglio, deve essere carta o inchiostro.
    fn check(image: &RgbaImage) {
        let (sheet, _) = clean(image).unwrap();
        for (i, c) in sheet.iter().enumerate() {
            let (x, y) = (i % WIDTH, i / WIDTH);
            let ink = drawing(x, y) == INK;
            let dark = c[0] < 100;
            assert_eq!(dark, ink, "{x},{y}: {c:?}");
            if !ink {
                assert!(c.iter().all(|&v| v > 225), "{x},{y}: {c:?}");
            }
        }
    }

    #[test]
    fn light_and_table_disappear() {
        check(&photo(drawing, |_, _| 1.0));
        check(&photo(drawing, |x, y| 1.0 - (x + y) as f32 / 900.0));
    }

    #[test]
    fn sharp_shadows_do_not_hide_the_drawing() {
        // Copre metà del foglio, tavolo compreso.
        check(&photo(drawing, |x, _| if x < 128 { 1.0 } else { 0.6 }));
    }

    #[test]
    fn a_large_grey_shape_is_not_a_shadow() {
        let grey = |x: usize, y: usize| {
            let inside = (80..160).contains(&x) && (70..130).contains(&y);
            if inside {
                PAPER.map(|c| c * 0.5)
            } else if on_table(x, y) {
                TABLE
            } else {
                PAPER
            }
        };
        let (sheet, _) = clean(&photo(grey, |_, _| 1.0)).unwrap();
        assert!(sheet[100 * WIDTH + 120][0] < 150);
        assert_eq!(sheet[40 * WIDTH + 120], WHITE);
    }

    /// Un reticolo di tratti larghi un pixel ogni quattro e, sotto, una riga piena.
    fn hatched(x: usize, y: usize) -> [f32; 3] {
        let crossed = (60..180).contains(&x) && (50..130).contains(&y);
        let bar = (60..180).contains(&x) && (145..155).contains(&y);
        if on_table(x, y) {
            TABLE
        } else if bar || crossed && (x % 4 == 0 || y % 4 == 0) {
            INK
        } else {
            PAPER
        }
    }

    #[test]
    fn crowded_strokes_are_divided_at_double_size() {
        let options = crate::Options {
            paper: true,
            ..Default::default()
        };
        let segment = |image: &RgbaImage| crate::Segmentation::new(image, &options).unwrap();
        let image = photo(hatched, |x, _| 1.0 - x as f32 / 900.0);
        let crossed = segment(&image);
        assert_eq!(crossed.scale(), 2);
        assert_eq!(crossed.labels().len(), 4 * WIDTH * HEIGHT);
        // Un solo inchiostro, e quasi ogni maglia del reticolo resta aperta.
        assert_eq!(crossed.palette().len(), 2);
        let holes = crossed.colors()[1..].iter().filter(|&&c| c == 0).count();
        assert!(holes > 500, "{holes}");
        let svg = crossed.draw(&Default::default(), &options).unwrap().svg;
        let size = format!("width=\"{WIDTH}\" height=\"{HEIGHT}\"");
        let view = format!("viewBox=\"0 0 {} {}\"", 2 * WIDTH, 2 * HEIGHT);
        assert!(
            svg.contains(&size) && svg.contains(&view),
            "{}",
            &svg[..200]
        );

        let simple = segment(&photo(drawing, |_, _| 1.0));
        assert_eq!(simple.scale(), 1);
        assert_eq!(simple.labels().len(), WIDTH * HEIGHT);
    }

    #[test]
    fn images_without_paper_are_refused() {
        // Strisce fitte, senza nessuna zona uniforme abbastanza grande.
        let stripes = photo(
            |x, y| {
                if (x / 16 + y / 16) % 2 == 0 {
                    PAPER
                } else {
                    INK
                }
            },
            |_, _| 1.0,
        );
        assert!(clean(&stripes).is_none());
    }

    #[test]
    fn extreme_sizes_do_not_panic() {
        for (w, h) in [(1, 1), (1, 9), (2, 2), (300, 1), (3, 40), (17, 16)] {
            for value in [0, 128, 255] {
                let pixels = vec![value; w * h * 4];
                let image = RgbaImage::new(w as u32, h as u32, pixels, &Limits::default()).unwrap();
                let _ = clean(&image);
                let options = crate::Options {
                    paper: true,
                    ..Default::default()
                };
                let _ = crate::vectorize(&image, &options);
            }
        }
    }
}
