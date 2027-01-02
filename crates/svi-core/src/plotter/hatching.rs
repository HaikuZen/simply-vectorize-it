//! Retino delle zone larghe: linee parallele percorse a zig-zag.

use super::field::{Field, Kind};
use super::strokes::Stroke;
use super::{Hatch, Plotter};
use crate::fit::{Point, point};

/// Distanza dal bordo di un collegamento tra due linee, in spessori della penna.
const LINK_MARGIN: f64 = 0.35;
/// Lunghezza massima di un collegamento, in passi.
const LINK: f64 = 3.0;

/// Tratto pieno di una linea del retino.
struct Span {
    line: i64,
    ends: [Point; 2],
}

struct Area<'a> {
    field: &'a Field,
    kinds: &'a [Kind],
    region: u32,
}

impl Area<'_> {
    fn holds(&self, p: Point, margin: f64) -> bool {
        if !self.field.contains(p) {
            return false;
        }
        let i = self.field.index(p);
        self.field.labels[i] == self.region
            && self.kinds[i] == Kind::Wide
            && (self.field.feature(i) - p).length() >= margin
    }

    fn joins(&self, a: Point, b: Point, margin: f64) -> bool {
        let n = ((b - a).length() / self.field.cell * 2.0).ceil().max(1.0);
        (0..=n as u32).all(|i| self.holds(a + (b - a) * (f64::from(i) / n), margin))
    }
}

/// `style` dà passo e angolo di ogni penna.
pub fn find(
    field: &Field,
    kinds: &[Kind],
    pens: &[Option<u32>],
    plotter: &Plotter,
    style: impl Fn(usize) -> (f64, f64),
) -> Vec<Stroke> {
    // Rettangolo che contiene la parte larga di ogni regione.
    let mut boxes: Vec<Option<[usize; 4]>> = vec![None; pens.len()];
    for (i, kind) in kinds.iter().enumerate() {
        if *kind == Kind::Wide {
            let (x, y) = (i % field.width, i / field.width);
            let b = boxes[field.labels[i] as usize].get_or_insert([x, y, x, y]);
            *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
    }
    let mut out = Vec::new();
    for (region, (area, pen)) in boxes.iter().zip(pens).enumerate() {
        let (Some(bounds), &Some(pen)) = (area, pen) else {
            continue;
        };
        let area = Area {
            field,
            kinds,
            region: region as u32,
        };
        let (step, angle) = style(pen as usize);
        let turns: &[f64] = match plotter.hatch {
            Hatch::None => &[],
            Hatch::Lines => &[0.0],
            Hatch::Cross => &[0.0, 90.0],
        };
        for turn in turns {
            let (sin, cos) = (angle + turn).to_radians().sin_cos();
            let spans = spans(&area, *bounds, point(cos, sin), step, plotter.pen);
            zigzag(&area, &spans, step, plotter.pen, |points| {
                out.push(Stroke {
                    pen,
                    region: area.region,
                    points,
                });
            });
        }
    }
    out
}

fn spans(area: &Area, bounds: [usize; 4], along: Point, step: f64, pen: f64) -> Vec<Span> {
    let cell = area.field.cell;
    let across = point(-along.y, along.x);
    let [x0, y0, x1, y1] = bounds.map(|v| v as f64 * cell);
    let corners = [
        (x0, y0),
        (x1 + cell, y0),
        (x0, y1 + cell),
        (x1 + cell, y1 + cell),
    ];
    let extent = |axis: Point| {
        let all = corners.map(|(x, y)| point(x, y).dot(axis));
        all.into_iter()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], v| {
                [a.min(v), b.max(v)]
            })
    };
    let ([from, to], [low, high]) = (extent(along), extent(across));
    let stride = cell / 2.0;
    let count = ((to - from) / stride).ceil() as usize;
    let mut out = Vec::new();
    // Le linee sono le stesse in tutto il foglio, così due zone vicine si accordano.
    for line in (low / step).ceil() as i64..=(high / step).floor() as i64 {
        let at = |i: usize| along * (from + i as f64 * stride) + across * (line as f64 * step);
        let mut start = None;
        for i in 0..=count {
            let inside = i < count && area.holds(at(i), pen / 2.0);
            match (inside, start) {
                (true, None) => start = Some(i),
                (false, Some(first)) => {
                    start = None;
                    let ends = [at(first), at(i - 1)];
                    if (ends[1] - ends[0]).length() >= pen {
                        out.push(Span { line, ends });
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// Percorre le linee avanti e indietro, passando alla successiva lungo il bordo.
fn zigzag(area: &Area, spans: &[Span], step: f64, pen: f64, mut push: impl FnMut(Vec<Point>)) {
    let mut used = vec![false; spans.len()];
    for first in 0..spans.len() {
        if used[first] {
            continue;
        }
        let (mut at, mut side) = (first, 1);
        let mut points = vec![spans[first].ends[0]];
        loop {
            used[at] = true;
            let end = spans[at].ends[side];
            points.push(end);
            // Le linee sono in ordine: la successiva è poco più avanti.
            let next = (at + 1..spans.len())
                .skip_while(|&j| spans[j].line == spans[at].line)
                .take_while(|&j| spans[j].line == spans[at].line + 1)
                .filter(|&j| !used[j])
                .map(|j| ((spans[j].ends[side] - end).length(), j))
                .filter(|&(gap, _)| gap <= LINK * step)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|&(_, j)| area.joins(end, spans[j].ends[side], LINK_MARGIN * pen));
            let Some((_, j)) = next else {
                break;
            };
            points.push(spans[j].ends[side]);
            at = j;
            side = 1 - side;
        }
        push(points);
    }
}
