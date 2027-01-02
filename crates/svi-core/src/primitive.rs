//! Riconoscimento di cerchi, ellissi e rettangoli arrotondati.
//!
//! I parametri si ricavano dai momenti dell'area racchiusa dai campioni, che
//! mediano il rumore su tutto il contorno. La primitiva si accetta solo se ogni
//! campione le è vicino quasi quanto alla curva che sostituirebbe.

use std::f64::consts::FRAC_PI_2;

use crate::fit::{Curve, Point, Samples, Segment, point};

/// Punti lungo un arco minore di mezzo giro diviso in `parts`, l'ultimo compreso.
pub fn flatten(
    from: Point,
    radii: Point,
    angle: f64,
    clockwise: bool,
    end: Point,
    parts: u32,
) -> Vec<Point> {
    // Nelle coordinate dell'ellisse l'arco è parte di un cerchio unitario.
    let (sin, cos) = angle.to_radians().sin_cos();
    let inward = |p: Point| {
        point(
            (p.x * cos + p.y * sin) / radii.x,
            (p.y * cos - p.x * sin) / radii.y,
        )
    };
    let (a, b) = (inward(from), inward(end));
    let half = (b - a) * 0.5;
    let rise = (1.0 - half.dot(half)).max(0.0).sqrt();
    let side = point(-half.y, half.x).unit().unwrap_or_default();
    let center = a + half + side * if clockwise { rise } else { -rise };
    let (u, v) = (a - center, b - center);
    let turn = u.cross(v).atan2(u.dot(v));
    (1..=parts)
        .map(|i| {
            if i == parts {
                return end;
            }
            let (sin_t, cos_t) = (turn * f64::from(i) / f64::from(parts)).sin_cos();
            let p = center + point(u.x * cos_t - u.y * sin_t, u.x * sin_t + u.y * cos_t);
            let (x, y) = (p.x * radii.x, p.y * radii.y);
            point(x * cos - y * sin, x * sin + y * cos)
        })
        .collect()
}

/// Area, baricentro e momenti centrali del secondo ordine di un poligono.
struct Moments {
    area: f64,
    center: Point,
    xx: f64,
    xy: f64,
    yy: f64,
}

fn moments(points: &[Point]) -> Option<Moments> {
    // Rispetto al primo punto, per non perdere cifre lontano dall'origine.
    let base = points[0];
    let (mut area, mut first) = (0.0, Point::default());
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for (i, &p) in points.iter().enumerate() {
        let (a, b) = (p - base, points[(i + 1) % points.len()] - base);
        let k = a.cross(b);
        area += k / 2.0;
        first = first + (a + b) * (k / 6.0);
        xx += k * (a.x * a.x + a.x * b.x + b.x * b.x) / 12.0;
        yy += k * (a.y * a.y + a.y * b.y + b.y * b.y) / 12.0;
        xy += k * (2.0 * (a.x * a.y + b.x * b.y) + a.x * b.y + b.x * a.y) / 24.0;
    }
    if area.abs() < 1.0 {
        return None;
    }
    let c = first * (1.0 / area);
    Some(Moments {
        area: area.abs(),
        center: base + c,
        xx: xx / area - c.x * c.x,
        xy: xy / area - c.x * c.y,
        yy: yy / area - c.y * c.y,
    })
}

/// Distanza con segno di un punto dalla primitiva.
enum Shape {
    Ellipse {
        center: Point,
        axis: Point,
        radii: Point,
    },
    Rounded {
        center: Point,
        half: Point,
        radius: f64,
    },
}

impl Shape {
    fn distance(&self, p: Point) -> f64 {
        match *self {
            Self::Ellipse {
                center,
                axis,
                radii,
            } => {
                let d = p - center;
                let (u, v) = (d.dot(axis) / radii.x, axis.cross(d) / radii.y);
                let level = u.hypot(v);
                let slope = (u / radii.x).hypot(v / radii.y);
                if slope < 1e-9 {
                    return -radii.y;
                }
                // Primo ordine: basta, perché si accettano solo scarti piccoli.
                (level - 1.0) * level / slope
            }
            Self::Rounded {
                center,
                half,
                radius,
            } => {
                let q = point(
                    (p.x - center.x).abs() - half.x + radius,
                    (p.y - center.y).abs() - half.y + radius,
                );
                point(q.x.max(0.0), q.y.max(0.0)).length() + q.x.max(q.y).min(0.0) - radius
            }
        }
    }

    /// Contorno in senso orario sullo schermo, come `clockwise`, o antiorario.
    fn curve(&self, clockwise: bool) -> Curve {
        let mut start = Point::default();
        let mut segments = Vec::new();
        match *self {
            Self::Ellipse {
                center,
                axis,
                radii,
            } => {
                let (a, b) = (axis * radii.x, point(-axis.y, axis.x) * radii.y);
                start = center + a;
                let angle = axis.y.atan2(axis.x).to_degrees();
                for end in [center + b, center - a, center - b, center + a] {
                    segments.push(Segment::Arc {
                        radii,
                        angle,
                        clockwise: true,
                        end,
                    });
                }
            }
            Self::Rounded {
                center,
                half,
                radius,
            } => {
                let corners = [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)];
                for (i, (sx, sy)) in corners.into_iter().enumerate() {
                    let corner = center + point(sx * half.x, sy * half.y);
                    let across = point(corner.x - sx * radius, corner.y);
                    let down = point(corner.x, corner.y - sy * radius);
                    let (from, end) = if i % 2 == 0 {
                        (across, down)
                    } else {
                        (down, across)
                    };
                    if i == 0 {
                        start = from;
                    } else {
                        segments.push(Segment::Line(from));
                    }
                    segments.push(Segment::Arc {
                        radii: point(radius, radius),
                        angle: 0.0,
                        clockwise: true,
                        end,
                    });
                }
                segments.push(Segment::Line(start));
            }
        }
        let curve = Curve { start, segments };
        if clockwise { curve } else { curve.reversed() }
    }
}

/// Primitiva che descrive una catena chiusa, se ce n'è una.
pub fn detect(samples: &Samples) -> Option<Curve> {
    let points = &samples.points;
    let m = moments(points)?;
    let clockwise = {
        let base = points[0];
        let doubled: f64 = points
            .windows(2)
            .map(|p| (p[0] - base).cross(p[1] - base))
            .sum();
        doubled > 0.0
    };
    let fits = |shape: &Shape| {
        let (mut total, mut worst) = (0.0, 0.0f64);
        for &p in points {
            let d = shape.distance(p).abs();
            total += d * d;
            worst = worst.max(d);
        }
        let mean = (total / points.len() as f64).sqrt();
        (mean <= samples.noise && worst <= samples.tolerance * REACH).then_some(mean)
    };
    let round = ellipse(&m, samples).and_then(|s| Some((fits(&s)?, s)));
    let square = rounded(&m, samples).and_then(|s| Some((fits(&s)?, s)));
    // Il rettangolo ha un parametro in più: deve meritarselo.
    let shape = match (round, square) {
        (Some((a, round)), Some((b, square))) => {
            if b < a * 0.7 {
                square
            } else {
                round
            }
        }
        (a, b) => a.or(b)?.1,
    };
    Some(shape.curve(clockwise))
}

fn ellipse(m: &Moments, samples: &Samples) -> Option<Shape> {
    let noise = samples.noise;
    // Per un'ellisse i momenti lungo gli assi sono un quarto dei semiassi al
    // quadrato.
    let half = (m.xx - m.yy) / 2.0;
    let root = half.hypot(m.xy);
    let middle = (m.xx + m.yy) / 2.0;
    if middle <= root {
        return None;
    }
    let mut radii = point(2.0 * (middle + root).sqrt(), 2.0 * (middle - root).sqrt());
    let mut axis = if half > 0.0 {
        point(half + root, m.xy)
    } else {
        point(m.xy, root - half)
    }
    .unit()
    .unwrap_or(point(1.0, 0.0));
    if radii.x - radii.y < noise {
        let radius = (radii.x * radii.y).sqrt();
        radii = point(radius, radius);
        axis = point(1.0, 0.0);
    }
    // Assi quasi paralleli all'immagine: si raddrizzano se lo scarto agli
    // estremi non si vede.
    let limit = noise / 2.0 / (radii.x - radii.y).max(1e-9);
    if axis.y.abs() < limit {
        axis = point(1.0, 0.0);
    } else if axis.x.abs() < limit {
        axis = point(1.0, 0.0);
        radii = point(radii.y, radii.x);
    }
    // Con pochi pixel di spessore è un tratto, non un'ellisse.
    if radii.x.min(radii.y) < 1.5 {
        return None;
    }
    // Il poligono dei campioni sta dentro la curva: lo scarto medio dice di
    // quanto, e la sua direzione corregge il centro.
    let mut center = m.center;
    for _ in 0..3 {
        let shape = Shape::Ellipse {
            center,
            axis,
            radii,
        };
        let (mut shift, mut grow) = (Point::default(), Point::default());
        let (mut uu, mut vv) = (0.0, 0.0);
        for &p in &samples.points {
            let d = p - center;
            let (u, v) = (d.dot(axis) / radii.x, axis.cross(d) / radii.y);
            // Normale nel riferimento degli assi.
            let Some(n) = point(u / radii.x, v / radii.y).unit() else {
                continue;
            };
            let gap = shape.distance(p);
            shift = shift + n * gap;
            uu += n.x * n.x;
            vv += n.y * n.y;
            grow = grow + point(n.x * n.x, n.y * n.y) * gap;
        }
        if uu < 1.0 || vv < 1.0 {
            return None;
        }
        center = center + axis * (shift.x / uu) + point(-axis.y, axis.x) * (shift.y / vv);
        if radii.x == radii.y {
            let by = (grow.x + grow.y) / (uu + vv);
            radii = radii + point(by, by);
        } else {
            radii = radii + point(grow.x / uu, grow.y / vv);
        }
    }
    Some(Shape::Ellipse {
        center,
        axis,
        radii,
    })
}

/// Una primitiva descrive tutto il contorno con pochi parametri: un campione
/// isolato può starle un po' più lontano che a una curva libera.
const REACH: f64 = 1.3;
/// Raggio sotto il quale gli angoli arrotondati non si distinguono da spigoli.
const MIN_RADIUS: f64 = 2.5;

fn rounded(m: &Moments, samples: &Samples) -> Option<Shape> {
    // Ogni lato è la media dei campioni che lo guardano da vicino, nella parte
    // centrale: con angoli molto arrotondati ne resta comunque l'estremo.
    let points = &samples.points;
    let extent = |f: &dyn Fn(Point) -> f64| {
        points
            .iter()
            .map(|&p| f(p))
            .fold(f64::NEG_INFINITY, f64::max)
    };
    let side = |f: &dyn Fn(Point) -> f64| {
        let limit = extent(f) - samples.noise * 2.0;
        let near = points.iter().map(|&p| f(p)).filter(|&v| v >= limit);
        let (sum, count) = near.fold((0.0, 0.0), |(s, c), v| (s + v, c + 1.0));
        sum / count
    };
    let (right, left) = (side(&|p| p.x), -side(&|p| -p.x));
    let (bottom, top) = (side(&|p| p.y), -side(&|p| -p.y));
    let half = point((right - left) / 2.0, (bottom - top) / 2.0);
    let missing = 4.0 * half.x * half.y - m.area;
    let radius = (missing / (4.0 - 2.0 * FRAC_PI_2)).max(0.0).sqrt();
    let limit = half.x.min(half.y);
    if radius < MIN_RADIUS || radius > limit + samples.noise {
        return None;
    }
    Some(Shape::Rounded {
        center: point((left + right) / 2.0, (top + bottom) / 2.0),
        half,
        radius: radius.min(limit),
    })
}
