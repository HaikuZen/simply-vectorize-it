//! Angoli di un foglio fotografato, da proporre per il ritaglio.

use crate::RgbaImage;
use crate::crop::turn;
use crate::paper::{BLOCK, Blocks, flatten, outline};

/// Il foglio deve riempire almeno questa parte dei quattro lati trovati:
/// un cerchio ne riempie 0,79.
const FILLED: f64 = 0.88;
/// Oltre questa parte dell'immagine non c'è niente da ritagliare.
const WHOLE: f64 = 0.98;
/// Distanza massima, in blocchi, tra il bordo cercato e quello stimato.
const REACH: f64 = 3.0;
/// Punti cercati su ogni lato, e quanti devono allinearsi.
const PROBES: usize = 80;
const MIN_PROBES: usize = 12;
/// Differenza minima di colore tra foglio e tavolo, su 255.
const MIN_STEP: f32 = 12.0;

/// Zone provate.
const CANDIDATES: usize = 3;

type Point = [f64; 2];
/// Un punto e una direzione.
type Line = (Point, Point);

fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn meet(a: Line, b: Line) -> Option<Point> {
    let d = cross(a.1, b.1);
    let t = cross(minus(b.0, a.0), b.1) / d;
    let p = [a.0[0] + t * a.1[0], a.0[1] + t * a.1[1]];
    (p[0].is_finite() && p[1].is_finite()).then_some(p)
}

fn area(points: &[Point]) -> f64 {
    let next = points.iter().cycle().skip(1);
    points
        .iter()
        .zip(next)
        .map(|(&a, &b)| cross(a, b))
        .sum::<f64>()
        / 2.0
}

/// Toglie lati finché ne restano quattro, prolungando i vicini: ogni volta
/// quello che aggiunge meno area.
fn four_sides(mut hull: Vec<Point>) -> Option<[Point; 4]> {
    while hull.len() > 4 {
        let n = hull.len();
        let at = |i: usize| hull[i % n];
        let (i, tip, _) = (0..n)
            .filter_map(|i| {
                // Il lato tra `b` e `c` sparisce, e i due vicini si incontrano.
                let (a, b, c, d) = (at(i), at(i + 1), at(i + 2), at(i + 3));
                let tip = meet((a, minus(b, a)), (d, minus(c, d)))?;
                let outside = turn(b, tip, c) > 0.0;
                let beyond = {
                    let (ab, at) = (minus(b, a), minus(tip, b));
                    ab[0] * at[0] + ab[1] * at[1] >= 0.0
                };
                (outside && beyond).then(|| (i, tip, turn(b, tip, c)))
            })
            .min_by(|x, y| x.2.total_cmp(&y.2))?;
        let (b, c) = ((i + 1) % n, (i + 2) % n);
        hull[b] = tip;
        hull.remove(c);
    }
    hull.try_into().ok()
}

/// Retta che passa vicino a più punti possibile, scartando i lontani.
fn straight(mut points: Vec<Point>) -> Option<Line> {
    for round in 0..4 {
        let n = points.len() as f64;
        if points.len() < MIN_PROBES {
            return None;
        }
        let mut middle = [0.0; 2];
        for p in &points {
            (0..2).for_each(|k| middle[k] += p[k] / n);
        }
        // Lungo `x` perché i punti sono nel riferimento del lato.
        let (mut xx, mut xy) = (0.0, 0.0);
        for p in &points {
            let d = minus(*p, middle);
            xx += d[0] * d[0];
            xy += d[0] * d[1];
        }
        let slope = xy / xx;
        if round == 3 {
            return slope.is_finite().then_some((middle, [1.0, slope]));
        }
        let gap = |p: &Point| (p[1] - middle[1] - slope * (p[0] - middle[0])).abs();
        let mut gaps: Vec<f64> = points.iter().map(gap).collect();
        let half = gaps.len() / 2;
        let typical = *gaps.select_nth_unstable_by(half, f64::total_cmp).1;
        points.retain(|p| gap(p) <= (2.5 * typical).max(1.0));
    }
    None
}

/// Il bordo vero vicino al lato tra `a` e `b`, che ha il foglio sulla destra.
fn edge(raw: &[[u8; 4]], size: [usize; 2], a: Point, b: Point, reach: f64) -> Option<Line> {
    let d = minus(b, a);
    let length = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let along = d.map(|v| v / length);
    let out = [along[1], -along[0]];
    let steps = (2.0 * reach) as usize;
    let mut points = Vec::new();
    for i in 0..PROBES {
        let at = length * (0.05 + 0.9 * i as f64 / (PROBES - 1) as f64);
        // Colori dall'interno del foglio verso l'esterno.
        let mut profile = Vec::with_capacity(steps);
        for step in 0..=steps {
            let away = step as f64 - reach;
            let mut sum = [0.0f32; 3];
            for side in -2..=2 {
                let t = at + f64::from(side);
                let p = [0, 1].map(|k| a[k] + t * along[k] + away * out[k]);
                if !(0..2).all(|k| (0.0..size[k] as f64).contains(&p[k])) {
                    break;
                }
                let c = raw[p[1] as usize * size[0] + p[0] as usize];
                (0..3).for_each(|k| sum[k] += f32::from(c[k]) / 5.0);
                if side == 2 {
                    profile.push(sum);
                }
            }
        }
        let inner = (reach / 2.0) as usize;
        if profile.len() <= inner + 2 {
            continue;
        }
        let gap =
            |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
        let paper =
            [0, 1, 2].map(|k| profile[..inner].iter().map(|c| c[k]).sum::<f32>() / inner as f32);
        let most = profile.iter().map(|&c| gap(paper, c)).fold(0.0, f32::max);
        if most < MIN_STEP {
            continue;
        }
        let first = profile.iter().position(|&c| gap(paper, c) > most / 2.0)?;
        if first == 0 {
            continue;
        }
        let (low, high) = (gap(paper, profile[first - 1]), gap(paper, profile[first]));
        let part = f64::from((most / 2.0 - low) / (high - low));
        points.push([at, first as f64 - 1.0 + part - reach]);
    }
    let (p, slope) = straight(points)?;
    let place = |p: Point| [0, 1].map(|k| a[k] + p[0] * along[k] + p[1] * out[k]);
    let from = place(p);
    Some((from, minus(place([p[0] + slope[0], p[1] + slope[1]]), from)))
}

impl RgbaImage {
    /// Angoli del foglio fotografato, in senso orario da quello più vicino
    /// all'origine. `None` se non si vede un foglio con qualcosa attorno.
    pub fn sheet(&self) -> Option<[[f64; 2]; 4]> {
        let raw = flatten(self);
        let blocks = Blocks::new(&raw, self.width as usize, self.height as usize);
        // In una figura piccola i blocchi sono troppo pochi per cercare dei lati.
        if blocks.side < BLOCK {
            return None;
        }
        // Un tavolo più grande del foglio può sembrare più probabile, ma non ha
        // quattro lati.
        let papers = blocks.papers(CANDIDATES);
        papers
            .iter()
            .find_map(|paper| self.four_corners(&raw, &blocks, paper))
    }

    fn four_corners(&self, raw: &[[u8; 4]], blocks: &Blocks, paper: &[bool]) -> Option<[Point; 4]> {
        let size = [self.width as usize, self.height as usize];
        let limits = [f64::from(self.width), f64::from(self.height)];
        let side = blocks.side as f64;
        let counts = [blocks.columns, blocks.rows];
        // Un blocco al margine dell'immagine arriva fino al margine.
        let hull: Vec<Point> = outline(blocks, paper)
            .into_iter()
            .map(|p| {
                [0, 1].map(|k| {
                    if p[k] == 0.0 {
                        0.0
                    } else if p[k] as usize == counts[k] - 1 {
                        limits[k]
                    } else {
                        (f64::from(p[k]) + 0.5) * side
                    }
                })
            })
            .collect();
        if hull.len() < 4 {
            return None;
        }
        let covered = area(&hull);
        let rough = four_sides(hull)?;
        if covered < FILLED * area(&rough) {
            return None;
        }
        let sides: Vec<Line> = (0..4)
            .map(|i| {
                let (a, b) = (rough[i], rough[(i + 1) % 4]);
                let cut = (0..2).any(|k| {
                    let at = |v: f64| (a[k] - v).abs() < side && (b[k] - v).abs() < side;
                    at(0.0) || at(limits[k])
                });
                let found = (!cut).then(|| edge(raw, size, a, b, REACH * side));
                found.flatten().unwrap_or((a, minus(b, a)))
            })
            .collect();
        let mut corners = [[0.0; 2]; 4];
        for (i, corner) in corners.iter_mut().enumerate() {
            let p = meet(sides[(i + 3) % 4], sides[i])?;
            *corner = [0, 1].map(|k| p[k].clamp(0.0, limits[k]));
        }
        let convex =
            (0..4).all(|i| turn(corners[i], corners[(i + 1) % 4], corners[(i + 2) % 4]) > 0.0);
        if !convex || area(&corners) > WHOLE * limits[0] * limits[1] {
            return None;
        }
        let first = (0..4).min_by(|&i, &j| {
            let sum = |i: usize| corners[i][0] + corners[i][1];
            sum(i).total_cmp(&sum(j))
        })?;
        corners.rotate_left(first);
        Some(corners)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Limits;

    fn image(width: u32, height: u32, color: impl Fn(f64, f64) -> [u8; 3]) -> RgbaImage {
        let pixels = (0..width * height).flat_map(|i| {
            let [r, g, b] = color(f64::from(i % width) + 0.5, f64::from(i / width) + 0.5);
            [r, g, b, 255]
        });
        RgbaImage::new(width, height, pixels.collect(), &Limits::default()).unwrap()
    }

    fn inside(corners: &[Point; 4], x: f64, y: f64) -> bool {
        (0..4).all(|i| turn(corners[i], corners[(i + 1) % 4], [x, y]) > 0.0)
    }

    fn check(corners: [Point; 4], color: impl Fn(f64, f64) -> [u8; 3]) {
        let found = image(400, 300, color).sheet().unwrap();
        for (a, b) in corners.iter().zip(found) {
            let d = minus(*a, b);
            assert!(
                d[0].abs() < 2.0 && d[1].abs() < 2.0,
                "{corners:?} {found:?}"
            );
        }
    }

    #[test]
    fn finds_the_corners() {
        for corners in [
            [[60.0, 40.0], [340.0, 40.0], [340.0, 260.0], [60.0, 260.0]],
            [[90.0, 50.0], [330.0, 30.0], [370.0, 270.0], [40.0, 240.0]],
            [[150.0, 20.0], [360.0, 130.0], [250.0, 280.0], [40.0, 170.0]],
        ] {
            check(corners, |x, y| {
                let drawn = (x - 200.0).abs() < 30.0 && (y - 150.0).abs() < 20.0;
                let light = 1.0 - x / 1600.0;
                let c = if !inside(&corners, x, y) {
                    [130.0, 90.0, 60.0]
                } else if drawn {
                    [40.0, 50.0, 90.0]
                } else {
                    [240.0, 238.0, 230.0]
                };
                c.map(|v: f64| (v * light) as u8)
            });
        }
    }

    #[test]
    fn a_sheet_can_leave_the_image() {
        let corners = [[80.0, 0.0], [400.0, 0.0], [400.0, 300.0], [80.0, 300.0]];
        check(
            corners,
            |x, _| if x < 80.0 { [90, 60, 40] } else { [240; 3] },
        );
    }

    #[test]
    fn nothing_to_cut() {
        assert!(image(200, 200, |_, _| [250; 3]).sheet().is_none());
        // Un disco bianco non è un foglio.
        let disc = image(300, 300, |x, y| {
            let d = [x - 150.0, y - 150.0];
            if d[0] * d[0] + d[1] * d[1] < 12_000.0 {
                [250; 3]
            } else {
                [30, 60, 120]
            }
        });
        assert!(disc.sheet().is_none());
        for (w, h) in [(1, 1), (1, 9), (2, 2), (300, 1), (17, 16)] {
            let _ = image(w, h, |x, _| [if x < 5.0 { 0 } else { 255 }; 3]).sheet();
        }
    }
}
