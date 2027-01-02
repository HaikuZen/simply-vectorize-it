//! Linee spezzate fitte: unione, semplificazione in curve e ordine.

use std::collections::BTreeMap;

use super::{Path, PlotStats};
use crate::fit::{Curve, Point, Segment, bezier, fit_cubic};

/// Linea di una penna, come punti fitti.
pub struct Stroke {
    pub pen: u32,
    pub region: u32,
    pub points: Vec<Point>,
}

impl Stroke {
    fn length(&self) -> f64 {
        self.points.windows(2).map(|p| (p[1] - p[0]).length()).sum()
    }

    /// Direzione in cui la linea esce da un estremo, misurata su un tratto lungo
    /// `reach`.
    fn leaving(&self, end: usize, reach: f64) -> Point {
        let p = &self.points;
        let n = p.len();
        let at = |i: usize| if end == 0 { p[i] } else { p[n - 1 - i] };
        let far = (1..n).find(|&i| (at(i) - at(0)).length() >= reach);
        (at(far.unwrap_or(n - 1)) - at(0))
            .unit()
            .unwrap_or_default()
    }
}

/// Unisce gli estremi della stessa penna più vicini di `reach`, cominciando da chi
/// prosegue dritto. Una linea che torna all'inizio ripete il primo punto.
pub fn join(strokes: Vec<Stroke>, reach: f64) -> Vec<Stroke> {
    unite(strokes, reach, reach, |a, b, gap| {
        // Un tratto corto non si chiude su sé stesso.
        let short = std::ptr::eq(a.0, b.0) && a.0.length() < 4.0 * reach;
        (!short).then(|| 1.0 + a.2.dot(b.2) + 2.0 * gap.length() / reach)
    })
}

/// Svolta massima ai due capi di un'interruzione, in radianti, e lunghezza minima
/// delle due linee rispetto all'interruzione.
const ALIGNED: f64 = 0.25;
const MIN_LENGTH: f64 = 3.0;

/// Chiude le interruzioni di una linea che prosegue dritta: un'altra la incrocia, o
/// l'inchiostro manca.
pub fn bridge(strokes: Vec<Stroke>, reach: f64, arm: f64) -> Vec<Stroke> {
    unite(strokes, reach, arm, |a, b, gap| {
        let along = gap.unit()?;
        let straight = along.dot(a.2 * -1.0).min(along.dot(b.2)) > ALIGNED.cos();
        let long = a.0.length().min(b.0.length()) > MIN_LENGTH * gap.length();
        (straight && long && !std::ptr::eq(a.0, b.0)).then(|| gap.length())
    })
}

/// Capo di una linea: dove sta e in che direzione la linea se ne allontana.
type End<'a> = (&'a Stroke, Point, Point);

/// Unisce a due a due i capi a cui `cost` dà un costo, dal minore. Il terzo
/// argomento di `cost` va dal primo capo al secondo.
fn unite(
    mut strokes: Vec<Stroke>,
    reach: f64,
    arm: f64,
    cost: impl Fn(End, End, Point) -> Option<f64>,
) -> Vec<Stroke> {
    strokes.retain(|s| s.points.len() > 1);
    let ends: Vec<(Point, Point)> = strokes
        .iter()
        .flat_map(|s| {
            [0, 1].map(|k| {
                let at = s.points[if k == 0 { 0 } else { s.points.len() - 1 }];
                (at, s.leaving(k, arm))
            })
        })
        .collect();
    let cell = |p: Point| [p.x, p.y].map(|v| (v / reach).floor() as i64);
    let mut places: BTreeMap<(u32, [i64; 2]), Vec<usize>> = BTreeMap::new();
    for (i, (p, _)) in ends.iter().enumerate() {
        let place = (strokes[i / 2].pen, cell(*p));
        places.entry(place).or_default().push(i);
    }
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, &(p, out)) in ends.iter().enumerate() {
        let stroke = &strokes[i / 2];
        let [x, y] = cell(p);
        for dy in -1..=1 {
            for dx in -1..=1 {
                for &j in places
                    .get(&(stroke.pen, [x + dx, y + dy]))
                    .into_iter()
                    .flatten()
                {
                    let gap = ends[j].0 - p;
                    if j > i && gap.length() <= reach {
                        let other = (&strokes[j / 2], ends[j].0, ends[j].1);
                        let cost = cost((stroke, p, out), other, gap);
                        pairs.extend(cost.map(|cost| (cost, i, j)));
                    }
                }
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    let mut mate = vec![usize::MAX; ends.len()];
    for (_, i, j) in pairs {
        if mate[i] == usize::MAX && mate[j] == usize::MAX {
            (mate[i], mate[j]) = (j, i);
        }
    }
    let mut used = vec![false; strokes.len()];
    let mut out = Vec::new();
    // Prima chi ha un capo libero, poi gli anelli.
    let starts = (0..ends.len()).filter(|&i| mate[i] == usize::MAX);
    for start in starts.chain((0..strokes.len()).map(|s| 2 * s)) {
        if used[start / 2] {
            continue;
        }
        let mut points: Vec<Point> = Vec::new();
        let mut at = start;
        loop {
            used[at / 2] = true;
            let next = &strokes[at / 2].points;
            let skip = usize::from(
                points
                    .last()
                    .is_some_and(|&p| (p - ends[at].0).length() < 1e-9),
            );
            if at % 2 == 0 {
                points.extend(next.iter().skip(skip));
            } else {
                points.extend(next.iter().rev().skip(skip));
            }
            at = mate[at ^ 1];
            if at == usize::MAX {
                break;
            }
            if used[at / 2] {
                points.push(points[0]);
                break;
            }
        }
        out.push(Stroke {
            points,
            ..strokes[start / 2]
        });
    }
    out
}

/// Toglie le linee corte che la penna ha già coperto passando accanto: ogni loro
/// punto è più vicino di `reach` a una linea più lunga.
pub fn uncovered(mut strokes: Vec<Stroke>, longest: f64, reach: f64) -> Vec<Stroke> {
    strokes.sort_by(|a, b| b.length().total_cmp(&a.length()));
    let cell = |p: Point| [p.x, p.y].map(|v| (v / reach).floor() as i64);
    let mut ink: BTreeMap<(u32, [i64; 2]), Vec<Point>> = BTreeMap::new();
    strokes.retain(|stroke| {
        let covered = |&p: &Point| {
            let [x, y] = cell(p);
            (-1..=1).any(|dy| {
                (-1..=1).any(|dx| {
                    ink.get(&(stroke.pen, [x + dx, y + dy]))
                        .is_some_and(|dots| dots.iter().any(|&d| (d - p).length() < reach))
                })
            })
        };
        if stroke.length() < longest && stroke.points.iter().all(covered) {
            return false;
        }
        let mut last = None;
        for &p in &stroke.points {
            // Basta un punto ogni mezzo raggio.
            if last.is_none_or(|l: Point| (p - l).length() > reach / 2.0) {
                ink.entry((stroke.pen, cell(p))).or_default().push(p);
                last = Some(p);
            }
        }
        true
    });
    strokes
}

/// Lati su cui si misura una svolta, in tolleranze, e svolta minima di uno spigolo.
const ARM: f64 = 5.0;
const TURN: f64 = 0.5;
/// In uno spigolo la svolta è concentrata: con lati lunghi la metà ne resta almeno
/// questa parte.
const SUDDEN: f64 = 0.7;
/// Una retta può scostarsi meno di una curva, e proseguirne la direzione.
const FLAT: f64 = 0.6;
const SAME_DIRECTION: f64 = 0.07;
/// Una curva sostituisce una retta se arriva almeno tanto più lontano.
const WORTH: f64 = 1.3;

/// Semplifica una linea entro la tolleranza.
pub fn fit(stroke: &Stroke, tolerance: f64) -> Path {
    let mut points = spaced(&stroke.points, tolerance / 2.0);
    let n = points.len();
    let closed = n > 3 && points[0] == points[n - 1];
    let mut corners = corners(&points, closed);
    if closed {
        points.pop();
        // Si comincia da uno spigolo, se c'è.
        let first = corners.first().copied().unwrap_or(0);
        points.rotate_left(first);
        points.push(points[0]);
        corners.iter_mut().for_each(|c| *c -= first);
    } else {
        corners.insert(0, 0);
    }
    let last = points.len() - 1;
    let round = closed && corners.is_empty();
    corners.push(last);
    let tangent = |i: usize| {
        let k = (1.5 * ARM) as usize * 2;
        let at = |i: isize| {
            if round {
                points[i.rem_euclid(last as isize) as usize]
            } else {
                points[i.clamp(0, last as isize) as usize]
            }
        };
        let i = i as isize;
        // Non oltre lo spigolo più vicino.
        let room = corners.iter().map(|&c| (c as isize - i).abs()).min();
        let k = if round {
            k as isize
        } else {
            room.unwrap_or(0).min(k as isize)
        };
        (at(i + k.max(1)) - at(i - k.max(1))).unit()
    };
    let mut segments = Vec::new();
    let mut from = 0;
    let mut direction = if round { tangent(0) } else { None };
    for &corner in &corners {
        while from < corner {
            let line = |to: usize| {
                let chord = points[to] - points[from];
                let Some(along) = chord.unit() else {
                    return false;
                };
                direction
                    .is_none_or(|d| d.cross(along).abs() < SAME_DIRECTION && d.dot(along) > 0.0)
                    && points[from + 1..to]
                        .iter()
                        .all(|&p| along.cross(p - points[from]).abs() <= FLAT * tolerance)
            };
            let arriving = |to: usize| {
                if to == corner && !(round && to == last) {
                    None
                } else {
                    tangent(to).map(|t| t * -1.0)
                }
            };
            let cubic = |to: usize| {
                let inner = &points[from + 1..to];
                let limit = f64::INFINITY;
                let (a, b, worst, ..) = fit_cubic(
                    inner,
                    points[from],
                    points[to],
                    direction,
                    arriving(to),
                    limit,
                    limit,
                );
                (worst <= tolerance).then_some((a, b))
            };
            let straight = farthest(from, corner, line);
            let curved = farthest(from, corner, |to| cubic(to).is_some());
            let bend = (curved - from) as f64 > WORTH * (straight - from) as f64;
            match cubic(curved).filter(|_| bend || direction.is_some() && !line(straight)) {
                Some((a, b)) => {
                    segments.push(Segment::Cubic(a, b, points[curved]));
                    direction = arriving(curved).map(|t| t * -1.0);
                    from = curved;
                }
                None => {
                    segments.push(Segment::Line(points[straight]));
                    direction = (points[straight] - points[from]).unit();
                    from = straight;
                }
            }
        }
        direction = None;
    }
    Path {
        curve: Curve {
            start: points[0],
            segments,
        },
        closed,
    }
}

/// Indice più lontano, fino a `last`, per cui vale la condizione; almeno il primo.
fn farthest(from: usize, last: usize, fits: impl Fn(usize) -> bool) -> usize {
    if fits(last) {
        return last;
    }
    let (mut good, mut step) = (from + 1, 2);
    while good + step < last && fits(good + step) {
        good += step;
        step *= 2;
    }
    let mut bad = (good + step).min(last);
    while bad - good > 1 {
        let middle = good.midpoint(bad);
        if fits(middle) {
            good = middle;
        } else {
            bad = middle;
        }
    }
    good
}

/// Punti a distanza quasi regolare, compresi gli spigoli netti.
fn spaced(points: &[Point], step: f64) -> Vec<Point> {
    let mut out = vec![points[0]];
    let sharp = |i: usize| {
        i > 0 && i + 1 < points.len() && {
            let (a, b) = (points[i] - points[i - 1], points[i + 1] - points[i]);
            a.cross(b).atan2(a.dot(b)).abs() > TURN
        }
    };
    let mut before = points[0];
    let mut since = 0.0;
    for (i, &p) in points.iter().enumerate().skip(1) {
        let length = (p - before).length();
        let mut left = step - since;
        while left < length {
            out.push(before + (p - before) * (left / length));
            left += step;
        }
        since = length - (left - step);
        if sharp(i) || i + 1 == points.len() {
            let end = out.len() - 1;
            if end > 0 && (p - out[end]).length() < step / 2.0 {
                out[end] = p;
            } else {
                out.push(p);
            }
            since = 0.0;
        }
        before = p;
    }
    out
}

/// Spigoli di una linea a punti regolari. In una linea chiusa l'ultimo punto ripete
/// il primo.
fn corners(points: &[Point], closed: bool) -> Vec<usize> {
    let n = points.len() - usize::from(closed);
    let turn = |i: usize, arm: usize| {
        let (a, b) = if closed {
            (points[(i + n - arm % n) % n], points[(i + arm) % n])
        } else {
            (points[i.saturating_sub(arm)], points[(i + arm).min(n - 1)])
        };
        let (u, v) = (points[i] - a, b - points[i]);
        u.cross(v).atan2(u.dot(v)).abs()
    };
    let arm = (2.0 * ARM) as usize;
    let found: Vec<(f64, usize)> = (usize::from(!closed)..n - usize::from(!closed))
        .map(|i| (turn(i, arm), i))
        .filter(|&(t, i)| t > TURN && turn(i, arm / 2) > SUDDEN * t)
        .collect();
    let strongest = |&&(t, i): &&(f64, usize)| {
        found.iter().all(|&(u, j)| {
            let apart = i.abs_diff(j);
            let apart = if closed { apart.min(n - apart) } else { apart };
            // A parità di svolta vince quella più concentrata, poi la prima.
            j == i || apart > arm / 2 || {
                let key = |t: f64, i: usize| t + turn(i, arm / 2) + turn(i, 2);
                let (a, b) = (key(t, i), key(u, j));
                a > b || (a == b && i < j)
            }
        })
    };
    found.iter().filter(strongest).map(|&(_, i)| i).collect()
}

/// Comincia un anello dal nodo più vicino.
fn turned(path: &mut Path, at: Point) {
    let near = |p: Point| (p - at).length();
    let segments = &mut path.curve.segments;
    let best = (0..segments.len())
        .min_by(|&a, &b| near(segments[a].end()).total_cmp(&near(segments[b].end())))
        .unwrap_or(0);
    let count = segments.len();
    path.curve.start = segments[best].end();
    segments.rotate_left((best + 1) % count);
}

/// Ordina le linee: ogni volta la più vicina alla penna, da uno dei due capi.
pub fn order(paths: &mut [Path], at: &mut Point) -> PlotStats {
    let mut stats = PlotStats::default();
    let (mut drawn, mut travel) = (0.0, 0.0);
    let mut ends: Vec<[Point; 2]> = paths
        .iter()
        .map(|p| {
            let c = &p.curve;
            [c.start, c.segments.last().map_or(c.start, Segment::end)]
        })
        .collect();
    for i in 0..paths.len() {
        let mut best = (f64::INFINITY, i, false);
        for (j, ends) in ends.iter().enumerate().skip(i) {
            for (k, &end) in ends.iter().enumerate() {
                let gap = end - *at;
                let gap = gap.dot(gap);
                if gap < best.0 {
                    best = (gap, j, k == 1);
                }
            }
        }
        let (_, j, backwards) = best;
        // Gli altri restano nell'ordine di partenza, che conta a parità di distanza.
        paths[i..=j].rotate_right(1);
        ends[i..=j].rotate_right(1);
        let path = &mut paths[i];
        if path.closed {
            turned(path, *at);
        } else if backwards {
            path.curve = path.curve.reversed();
        }
        travel += (path.curve.start - *at).length();
        *at = path.curve.start;
        for segment in &path.curve.segments {
            drawn += match *segment {
                Segment::Cubic(a, b, p) => {
                    let curve = [*at, a, b, p];
                    let point = |i: u32| bezier(curve, f64::from(i) / 16.0).0;
                    (0..16).map(|i| (point(i + 1) - point(i)).length()).sum()
                }
                _ => (segment.end() - *at).length(),
            };
            *at = segment.end();
        }
        stats.segments += path.curve.segments.len() as u32;
        stats.strokes += 1;
    }
    stats.drawn = drawn.round() as u64;
    stats.travel = travel.round() as u64;
    stats
}
