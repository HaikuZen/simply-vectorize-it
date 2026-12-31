//! Curve approssimate con pochissimi nodi, per i tratti sotto le giunture.
//!
//! Le forme opache disegnate sopra coprono tutta l'immagine: il tratto si vede
//! solo attraverso i loro bordi sfumati, quindi basta che passi vicino.

use crate::fit::{Curve, Point, Segment, fit_cubic};

/// Larghezza dei tratti: abbastanza da coprire i pixel sfumati nonostante lo
/// scostamento.
pub const WIDTH: f64 = 1.5;
/// Distanza massima dal confine.
const SLACK: f64 = 0.5;
/// Quanto accorciare le estremità che sporgerebbero su una forma già disegnata.
const TRIM: f64 = 1.0;
/// Distanza tra due campioni, in pixel.
const STEP: f64 = 1.0;
/// Parti in cui si campiona ogni curva, al massimo.
const MAX_STEPS: f64 = 64.0;

/// Percorso che passa vicino a tutti i punti delle curve date, ognuna delle
/// quali comincia dove finisce la precedente. Con `trim` si ferma poco prima
/// delle estremità, se non è chiuso.
pub fn loosen(curves: &[Curve], trim: bool) -> Curve {
    let mut points = sample(curves);
    if trim && points[0] != points[points.len() - 1] {
        for _ in 0..2 {
            shorten(&mut points, TRIM);
            points.reverse();
        }
    }
    let mut segments = Vec::new();
    let mut from = 0;
    while from + 1 < points.len() {
        // Il tratto più lungo si cerca raddoppiando e poi per bisezione.
        let mut good = (from + 1, Segment::Line(points[from + 1]));
        let mut bad = points.len();
        let mut length = 2;
        loop {
            let to = if bad == points.len() {
                (from + length).min(points.len() - 1)
            } else {
                usize::midpoint(good.0, bad)
            };
            if to <= good.0 {
                break;
            }
            match span(&points[from..=to]) {
                Some(segment) => good = (to, segment),
                None => bad = to,
            }
            length *= 2;
        }
        from = good.0;
        segments.push(good.1);
    }
    Curve {
        start: points[0],
        segments,
    }
}

/// Toglie la parte finale, lunga `trim`, senza superare un terzo del percorso.
fn shorten(points: &mut Vec<Point>, trim: f64) {
    let length: f64 = points.windows(2).map(|p| (p[1] - p[0]).length()).sum();
    let mut trim = trim.min(length / 3.0);
    while let [.., before, last] = points[..] {
        let step = last - before;
        let length = step.length();
        if length > trim {
            let end = points.len() - 1;
            points[end] = last - step * (trim / length);
            break;
        }
        trim -= length;
        points.pop();
    }
}

/// Un solo segmento per tutti i punti, se resta abbastanza vicino.
fn span(points: &[Point]) -> Option<Segment> {
    let (from, to) = (points[0], points[points.len() - 1]);
    let inner = &points[1..points.len() - 1];
    if let Some(direction) = (to - from).unit() {
        let length = (to - from).length();
        let near = |p: &Point| {
            let along = (*p - from).dot(direction);
            (*p - from).cross(direction).abs() <= SLACK
                && (-SLACK..=length + SLACK).contains(&along)
        };
        if inner.iter().all(near) {
            return Some(Segment::Line(to));
        }
    }
    let (c1, c2, worst, ..) = fit_cubic(inner, from, to, None, None, f64::INFINITY);
    (worst <= SLACK).then_some(Segment::Cubic(c1, c2, to))
}

fn sample(curves: &[Curve]) -> Vec<Point> {
    let mut points = vec![curves[0].start];
    for curve in curves {
        let mut from = curve.start;
        for segment in &curve.segments {
            let to = segment.end();
            let mut push = |length: f64, at: &dyn Fn(f64) -> Point| {
                let steps = (length / STEP).ceil().clamp(1.0, MAX_STEPS);
                for i in 1..=steps as usize {
                    points.push(at(i as f64 / steps));
                }
            };
            match *segment {
                Segment::Cubic(a, b, _) => {
                    let length = (a - from).length() + (b - a).length() + (to - b).length();
                    push(length, &|t| {
                        let s = 1.0 - t;
                        from * (s * s * s)
                            + a * (3.0 * s * s * t)
                            + b * (3.0 * s * t * t)
                            + to * (t * t * t)
                    });
                }
                // Le primitive, con i loro archi, sono contorni chiusi dentro
                // una sola regione: tra forme opache non hanno giunture.
                _ => push((to - from).length(), &|t| from + (to - from) * t),
            }
            from = to;
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::point;

    #[test]
    fn a_wavy_path_becomes_a_few_close_segments() {
        // Due metà di un'onda dolce, spezzate in tante piccole rette.
        let wave = |i: i32| point(f64::from(i), 20.0 + 0.3 * f64::from(i % 2));
        let curve = |from: i32, to: i32| Curve {
            start: wave(from),
            segments: (from + 1..=to).map(|i| Segment::Line(wave(i))).collect(),
        };
        let halves = [curve(0, 50), curve(50, 100)];
        let loose = loosen(&halves, false);
        assert_eq!(loose.start, wave(0));
        assert_eq!(loose.segments, [Segment::Line(wave(100))]);
        let trimmed = loosen(&halves, true);
        assert!((trimmed.start.x - 1.0).abs() < 0.1);
        assert!((trimmed.segments[0].end().x - 99.0).abs() < 0.1);
    }

    #[test]
    fn tiny_and_closed_paths_survive() {
        let dot = |to| Curve {
            start: point(3.0, 3.0),
            segments: vec![Segment::Line(to)],
        };
        assert_eq!(loosen(&[dot(point(3.0, 3.0))], true).segments.len(), 1);
        assert_eq!(loosen(&[dot(point(3.1, 3.0))], true).segments.len(), 1);
        let square = [(9.0, 0.0), (9.0, 9.0), (0.0, 9.0), (0.0, 0.0)];
        let closed = Curve {
            start: point(0.0, 0.0),
            segments: square.map(|(x, y)| Segment::Line(point(x, y))).to_vec(),
        };
        let loose = loosen(&[closed], true);
        assert_eq!(loose.start, point(0.0, 0.0));
        assert_eq!(loose.segments.last().unwrap().end(), loose.start);
    }
}
