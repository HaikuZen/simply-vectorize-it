//! Contorni delle zone larghe: ogni confine una volta sola.

use super::field::{Field, Kind};
use super::strokes::Stroke;
use super::{Pens, Plotter};
use crate::fit::{Point, point};
use crate::topology::Topology;

/// Un tratto di confine non disegnato fino a tante larghezze massime, tra due
/// disegnati, si disegna: è il capo di una linea che tocca la zona.
const BRIDGE: f64 = 1.2;
/// Distanza massima tra i due lati da cui parte una linea, in larghezze massime.
const NECK: f64 = 1.5;

pub struct Borders {
    pub strokes: Vec<Stroke>,
    /// Chiusure dove una zona larga diventa una linea.
    necks: Vec<(u32, [Point; 2])>,
}

/// Cosa c'è accanto a un campione del bordo, da un lato.
fn beside(field: &Field, kinds: &[Kind], sample: Point, normal: Point, region: u32) -> Kind {
    let cell = field.index(sample + normal * (0.75 * field.cell));
    if field.labels[cell] == region {
        return kinds[cell];
    }
    let center = field.index(sample);
    let near = field.around(center).into_iter().chain([center]);
    near.filter(|&j| j != usize::MAX && field.labels[j] == region)
        .map(|j| ((field.center(j) - sample).length(), j))
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map_or(Kind::Empty, |(_, j)| kinds[j])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// Niente da disegnare.
    Skip,
    /// Lo disegna già una linea di un'altra regione.
    Covered,
    Draw(u32),
}

pub fn find(
    field: &Field,
    topology: &Topology,
    pens: &Pens,
    kinds: &[Kind],
    plotter: &Plotter,
) -> Borders {
    let pen = |region: u32| pens.of[region as usize];
    let mut sides: Vec<[Kind; 2]> = vec![[Kind::Empty; 2]; field.samples.len()];
    for (border, chain) in field.borders.iter().zip(&topology.chains) {
        let points = &field.samples[border.first..border.first + border.count];
        for i in 0..border.count {
            let along = points[(i + 1).min(border.count - 1)] - points[i.saturating_sub(1)];
            let Some(along) = along.unit() else {
                continue;
            };
            // Con le ordinate verso il basso la sinistra è in senso antiorario.
            let left = point(along.y, -along.x);
            sides[border.first + i] = [(chain.left, left), (chain.right, left * -1.0)].map(
                |(region, normal)| match pen(region) {
                    Some(_) => beside(field, kinds, points[i], normal, region),
                    None => Kind::Empty,
                },
            );
        }
    }
    let mut marks: Vec<Mark> = Vec::with_capacity(sides.len());
    for (border, chain) in field.borders.iter().zip(&topology.chains) {
        for side in &sides[border.first..border.first + border.count] {
            let wide = [(side[0], chain.left), (side[1], chain.right)]
                .into_iter()
                .filter(|(kind, _)| *kind == Kind::Wide)
                .filter_map(|(_, region)| pen(region))
                .max();
            marks.push(match wide {
                None => Mark::Skip,
                Some(_) if side.contains(&Kind::Line) => Mark::Covered,
                Some(pen) => Mark::Draw(pen),
            });
        }
    }
    bridge(field, topology, &sides, &mut marks, pens, plotter);

    let mut strokes = Vec::new();
    let mut ends: Vec<(u32, Point)> = Vec::new();
    for (border, chain) in field.borders.iter().zip(&topology.chains) {
        let range = border.first..border.first + border.count;
        let points = &field.samples[range.clone()];
        let marks = &marks[range.clone()];
        let sides = &sides[range];
        let mut from = 0;
        for run in marks.chunk_by(|a, b| a == b) {
            let to = from + run.len();
            if let Mark::Draw(pen) = run[0] {
                // Fino al campione successivo, così due tratti vicini si toccano.
                let end = (to + 1).min(marks.len());
                strokes.push(Stroke {
                    pen,
                    region: chain.left,
                    points: points[from..end].to_vec(),
                });
                // Accanto, la stessa regione diventa una linea.
                let neighbours = [(from.checked_sub(1), from), (Some(to), end - 1)];
                for (beyond, at) in neighbours {
                    let Some(beyond) = beyond.filter(|&b| b < marks.len()) else {
                        continue;
                    };
                    for (k, region) in [chain.left, chain.right].into_iter().enumerate() {
                        if sides[beyond][k] == Kind::Line {
                            ends.push((region, points[at]));
                        }
                    }
                }
            }
            from = to;
        }
    }
    ends.sort_by_key(|end| end.0);
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, a) in ends.iter().enumerate() {
        let same = ends[i + 1..].iter().take_while(|b| b.0 == a.0);
        for (j, b) in (i + 1..).zip(same) {
            let gap = (a.1 - b.1).length();
            if gap <= NECK * plotter.max_line && gap > 0.0 {
                pairs.push((gap, i, j));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    let mut free = vec![true; ends.len()];
    let mut necks = Vec::new();
    for (_, i, j) in pairs {
        if free[i] && free[j] {
            (free[i], free[j]) = (false, false);
            let (region, points) = (ends[i].0, [ends[i].1, ends[j].1]);
            if let Some(pen) = pen(region) {
                strokes.push(Stroke {
                    pen,
                    region,
                    points: points.to_vec(),
                });
            }
            necks.push((region, points));
        }
    }
    Borders { strokes, necks }
}

/// Lungo il giro di ogni zona larga disegna i tratti brevi saltati perché vi
/// arriva il capo di una linea.
fn bridge(
    field: &Field,
    topology: &Topology,
    sides: &[[Kind; 2]],
    marks: &mut [Mark],
    pens: &Pens,
    plotter: &Plotter,
) {
    let longest = BRIDGE * plotter.max_line;
    for ring in &topology.loops {
        let Some(pen) = pens.of[ring.region as usize] else {
            continue;
        };
        // La regione resta a sinistra.
        let mut turn: Vec<(usize, usize)> = Vec::new();
        for step in &ring.steps {
            let border = &field.borders[step.chain as usize];
            let range = border.first..border.first + border.count;
            if step.reversed {
                turn.extend(range.rev().map(|i| (i, 1)));
            } else {
                turn.extend(range.map(|i| (i, 0)));
            }
        }
        let n = turn.len();
        let draws = |marks: &[Mark], k: usize| matches!(marks[turn[k % n].0], Mark::Draw(_));
        let Some(first) = (0..n).find(|&k| draws(marks, k)) else {
            continue;
        };
        let mut k = first;
        while k < first + n {
            if draws(marks, k) {
                k += 1;
                continue;
            }
            let from = k;
            let mut length = 0.0;
            let mut wide = true;
            while k < first + n && !draws(marks, k) {
                let (i, side) = turn[k % n];
                wide &= sides[i][side] == Kind::Wide;
                let before = turn[(k + n - 1) % n].0;
                length += (field.samples[i] - field.samples[before]).length();
                k += 1;
            }
            if wide && length <= longest {
                for k in from..k {
                    marks[turn[k % n].0] = Mark::Draw(pen);
                }
            }
        }
    }
}

impl Borders {
    /// Accorcia le linee che entrano in una zona larga fino alla sua chiusura.
    pub fn trim(&self, lines: &mut [Stroke]) {
        for &(region, [a, b]) in &self.necks {
            for line in lines.iter_mut().filter(|l| l.region == region) {
                let crossing = |p: &[Point]| {
                    let (along, across) = (p[1] - p[0], b - a);
                    let cross = along.cross(across);
                    if cross.abs() < 1e-12 {
                        return None;
                    }
                    let t = (a - p[0]).cross(across) / cross;
                    let u = (a - p[0]).cross(along) / cross;
                    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| p[0] + along * t)
                };
                let found = line
                    .points
                    .windows(2)
                    .enumerate()
                    .find_map(|(i, p)| crossing(p).map(|c| (i, c)));
                if let Some((i, cut)) = found {
                    // Il pezzo più corto è quello dentro la zona.
                    if i + 1 < line.points.len() / 2 {
                        line.points.drain(..i);
                        line.points[0] = cut;
                    } else {
                        line.points.truncate(i + 1);
                        line.points.push(cut);
                    }
                }
            }
        }
    }
}
