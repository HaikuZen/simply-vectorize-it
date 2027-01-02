//! Griglia con la regione di ogni casella e il punto di bordo più vicino.

use std::f64::consts::FRAC_PI_2;

use super::centers::Centers;
use super::{OUTSIDE, Plotter};
use crate::fit::{Curve, Point, Segment, point};
use crate::primitive::flatten;
use crate::topology::Topology;

/// Lato massimo di una casella, in millimetri e in parti della penna.
const MAX_CELL: f64 = 0.1;
const PEN_CELLS: f64 = 5.0;
/// Caselle per lato di un pixel dell'immagine, se non diventano troppe.
const PIXEL_CELLS: f64 = 2.0;
const MAX_CELLS: f64 = 12e6;
/// Distanza tra due campioni del bordo, in caselle.
const SPACING: f64 = 0.7;
pub const NONE: u32 = u32::MAX;

/// Una catena campionata.
pub struct Border {
    /// Primo campione in [`Field::samples`].
    pub first: usize,
    pub count: usize,
}

pub struct Field {
    pub width: usize,
    pub height: usize,
    pub cell: f64,
    pub labels: Vec<u32>,
    pub samples: Vec<Point>,
    pub borders: Vec<Border>,
    /// Punto del bordo più vicino al centro di ogni casella.
    features: Vec<[f32; 2]>,
}

/// A cosa appartiene una casella.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Foglio, o niente.
    Empty,
    /// Tratto sottile, disegnato con la linea centrale.
    Line,
    /// Zona più larga, disegnata con il contorno.
    Wide,
}

impl Field {
    pub fn new(
        topology: &Topology,
        curves: &[Curve],
        scale: f64,
        [width, height]: [f64; 2],
        plotter: &Plotter,
    ) -> Self {
        let cell = MAX_CELL
            .min(plotter.pen / PEN_CELLS)
            .min(scale / PIXEL_CELLS)
            .max((width * height / MAX_CELLS).sqrt());
        let mut samples = Vec::new();
        let borders: Vec<Border> = curves
            .iter()
            .map(|curve| sample(curve, scale, cell * SPACING, &mut samples))
            .collect();
        let mut field = Self {
            width: (width / cell).ceil().max(1.0) as usize,
            height: (height / cell).ceil().max(1.0) as usize,
            cell,
            labels: Vec::new(),
            samples,
            borders,
            features: Vec::new(),
        };
        field.labels = field.fill(topology);
        let mut nearest = vec![NONE; field.labels.len()];
        for (i, &p) in field.samples.iter().enumerate() {
            let at = field.index(p);
            let center = field.center(at);
            let gap = (p - center).length();
            let old = nearest[at];
            if old == NONE || gap < (field.samples[old as usize] - center).length() {
                nearest[at] = i as u32;
            }
        }
        field.spread(&mut nearest, |i| field.samples[i as usize], |_, _| true, 1);
        field.features = field.project(&nearest);
        field
    }

    pub fn index(&self, p: Point) -> usize {
        let clamp = |v: f64, n: usize| ((v / self.cell).max(0.0) as usize).min(n - 1);
        clamp(p.y, self.height) * self.width + clamp(p.x, self.width)
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= 0.0
            && p.y >= 0.0
            && p.x < self.width as f64 * self.cell
            && p.y < self.height as f64 * self.cell
    }

    pub fn center(&self, i: usize) -> Point {
        let (x, y) = (i % self.width, i / self.width);
        point((x as f64 + 0.5) * self.cell, (y as f64 + 0.5) * self.cell)
    }

    /// Punto del bordo più vicino a una casella.
    pub fn feature(&self, i: usize) -> Point {
        let [x, y] = self.features[i];
        point(f64::from(x), f64::from(y))
    }

    /// Dal campione più vicino al punto più vicino sui due lati che vi arrivano.
    fn project(&self, nearest: &[u32]) -> Vec<[f32; 2]> {
        let mut last = vec![true; self.samples.len()];
        for border in &self.borders {
            last[border.first..border.first + border.count - 1].fill(false);
        }
        nearest
            .iter()
            .enumerate()
            .map(|(i, &n)| {
                if n == NONE {
                    return [f32::INFINITY; 2];
                }
                let n = n as usize;
                let center = self.center(i);
                let at = self.samples[n];
                let on = |to: Point| {
                    let side = to - at;
                    let t = (center - at).dot(side) / side.dot(side).max(1e-12);
                    at + side * t.clamp(0.0, 1.0)
                };
                let before = (n > 0 && !last[n - 1]).then(|| on(self.samples[n - 1]));
                let after = (!last[n]).then(|| on(self.samples[n + 1]));
                let gap = |p: &Point| (*p - center).length();
                let best = [before, after]
                    .into_iter()
                    .flatten()
                    .fold(at, |a, b| if gap(&b) < gap(&a) { b } else { a });
                [best.x as f32, best.y as f32]
            })
            .collect()
    }

    /// Distanza del bordo dal centro di una casella.
    pub fn depth(&self, i: usize) -> f64 {
        (self.feature(i) - self.center(i)).length()
    }

    /// Le otto caselle attorno, in senso orario da destra; [`usize::MAX`] fuori.
    pub fn around(&self, i: usize) -> [usize; 8] {
        let (x, y) = (i % self.width, i / self.width);
        let (right, down) = (x + 1 < self.width, y + 1 < self.height);
        let (left, up) = (x > 0, y > 0);
        let w = self.width;
        let pick = |inside: bool, at: usize| if inside { at } else { usize::MAX };
        [
            pick(right, i + 1),
            pick(right && down, i + w + 1),
            pick(down, i + w),
            pick(left && down, (i + w).wrapping_sub(1)),
            pick(left, i.wrapping_sub(1)),
            pick(left && up, i.wrapping_sub(w + 1)),
            pick(up, i.wrapping_sub(w)),
            pick(right && up, i.wrapping_sub(w).wrapping_add(1)),
        ]
    }

    /// Regione di ogni casella: su ogni riga conta l'ultimo confine incontrato.
    fn fill(&self, topology: &Topology) -> Vec<u32> {
        let mut rows: Vec<Vec<(f64, [u32; 2])>> = vec![Vec::new(); self.height];
        for (border, chain) in self.borders.iter().zip(&topology.chains) {
            let points = &self.samples[border.first..border.first + border.count];
            for p in points.windows(2) {
                let (a, b) = (p[0], p[1]);
                // Regioni prima e dopo: scendendo, dopo c'è quella di sinistra.
                let label = if b.y > a.y {
                    [chain.right, chain.left]
                } else {
                    [chain.left, chain.right]
                };
                let (low, high) = (a.y.min(b.y), a.y.max(b.y));
                let row = |y: f64| (y / self.cell - 0.5).ceil().max(0.0) as usize;
                for (j, row) in rows.iter_mut().enumerate().take(row(high)).skip(row(low)) {
                    let y = (j as f64 + 0.5) * self.cell;
                    row.push((a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y), label));
                }
            }
        }
        let mut labels = Vec::with_capacity(self.width * self.height);
        for mut row in rows {
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut label = OUTSIDE;
            let mut next = 0;
            for x in 0..self.width {
                let center = (x as f64 + 0.5) * self.cell;
                let end = next + row[next..].iter().take_while(|c| c.0 <= center).count();
                while next < end {
                    // Su una punta due confini si incrociano nello stesso punto, in
                    // un ordine qualsiasi: si segue chi parte da dove si è.
                    let follows = (next..end).find(|&k| row[k].1[0] == label);
                    row.swap(next, follows.unwrap_or(next));
                    label = row[next].1[1];
                    next += 1;
                }
                labels.push(label);
            }
        }
        labels
    }

    /// Propaga da una casella all'altra la sorgente più vicina, avanti e indietro.
    fn spread(
        &self,
        nearest: &mut [u32],
        at: impl Fn(u32) -> Point,
        open: impl Fn(usize, usize) -> bool,
        rounds: usize,
    ) {
        let (w, h) = (self.width, self.height);
        let mut gaps: Vec<f32> = nearest
            .iter()
            .enumerate()
            .map(|(i, &n)| match n {
                NONE => f32::INFINITY,
                n => (at(n) - self.center(i)).length() as f32,
            })
            .collect();
        let mut improve = |i: usize, j: usize| {
            let other = nearest[j];
            if other == NONE || other == nearest[i] || !open(i, j) {
                return false;
            }
            let gap = (at(other) - self.center(i)).length() as f32;
            let better = gap < gaps[i];
            if better {
                gaps[i] = gap;
                nearest[i] = other;
            }
            better
        };
        for _ in 0..rounds {
            let mut changed = false;
            for down in [true, false] {
                for k in 0..h {
                    let y = if down { k } else { h - 1 - k };
                    if k > 0 {
                        let from = if down { (y - 1) * w } else { (y + 1) * w };
                        for x in 0..w {
                            for dx in [0, 1, usize::MAX] {
                                let x2 = x.wrapping_add(dx);
                                if x2 < w {
                                    changed |= improve(y * w + x, from + x2);
                                }
                            }
                        }
                    }
                    for x in 1..w {
                        changed |= improve(y * w + x, y * w + x - 1);
                    }
                    for x in (1..w).rev() {
                        changed |= improve(y * w + x - 1, y * w + x);
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Dice per ogni casella se appartiene a un tratto sottile o a una zona larga:
    /// decide la sorgente più vicina dentro la stessa regione.
    pub fn kinds(&self, centers: &Centers) -> Vec<Kind> {
        let mut nearest: Vec<u32> = (0..self.labels.len() as u32)
            .map(|i| match centers.sources[i as usize] {
                Kind::Empty => NONE,
                _ => i,
            })
            .collect();
        self.spread(
            &mut nearest,
            |i| self.center(i as usize),
            |i, j| self.labels[i] == self.labels[j],
            8,
        );
        nearest
            .into_iter()
            .map(|n| match n {
                NONE => Kind::Empty,
                n => centers.sources[n as usize],
            })
            .collect()
    }
}

fn sample(curve: &Curve, scale: f64, spacing: f64, out: &mut Vec<Point>) -> Border {
    let first = out.len();
    let mut at = curve.start * scale;
    out.push(at);
    for segment in &curve.segments {
        let end = segment.end() * scale;
        match *segment {
            Segment::Line(_) => {
                let n = ((end - at).length() / spacing).ceil().max(1.0);
                out.extend((1..n as usize).map(|i| at + (end - at) * (i as f64 / n)));
            }
            Segment::Cubic(a, b, _) => {
                let (a, b) = (a * scale, b * scale);
                let length = (a - at).length() + (b - a).length() + (end - b).length();
                let n = (length / spacing).ceil().max(1.0);
                out.extend((1..n as usize).map(|i| {
                    let t = i as f64 / n;
                    let u = 1.0 - t;
                    at * (u * u * u)
                        + a * (3.0 * u * u * t)
                        + b * (3.0 * u * t * t)
                        + end * (t * t * t)
                }));
            }
            Segment::Arc {
                radii,
                angle,
                clockwise,
                ..
            } => {
                let radii = radii * scale;
                let n = ((end - at).length() * FRAC_PI_2 / spacing).ceil().max(1.0);
                out.extend(flatten(at, radii, angle, clockwise, end, n as u32));
                out.pop();
            }
        }
        out.push(end);
        at = end;
    }
    Border {
        first,
        count: out.len() - first,
    }
}
