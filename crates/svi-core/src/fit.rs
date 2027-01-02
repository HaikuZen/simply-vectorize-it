//! Da catene di lati del reticolo a segmenti e Bézier cubiche.
//!
//! Senza anti-aliasing un pixel appartiene alla forma che ne contiene il
//! centro. Il bordo vero passa quindi tra i centri dei due pixel ai lati di
//! ogni lato unitario: il punto medio del lato lo stima con un errore massimo
//! di mezzo pixel. Con l'anti-aliasing `edge` dà campioni molto più precisi, e
//! le soglie di questo modulo si stringono di conseguenza.

use std::collections::BTreeMap;
use std::ops::{Add, Mul, Sub};

use crate::edge::{Edges, Trace};
use crate::primitive;
use crate::refine::refine;
use crate::strand::{Strand, strands};
use crate::topology::{Chain, OUTSIDE, Topology, Vertex};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Add for Point {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        point(self.x + o.x, self.y + o.y)
    }
}

impl Sub for Point {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        point(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f64> for Point {
    type Output = Self;
    fn mul(self, k: f64) -> Self {
        point(self.x * k, self.y * k)
    }
}

impl Point {
    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y
    }

    pub fn cross(self, o: Self) -> f64 {
        self.x * o.y - self.y * o.x
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    pub fn unit(self) -> Option<Self> {
        let length = self.length();
        (length > 1e-9).then(|| self * (1.0 / length))
    }
}

pub fn point(x: f64, y: f64) -> Point {
    Point { x, y }
}

fn from_vertex((x, y): Vertex) -> Point {
    point(f64::from(x), f64::from(y))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Segment {
    Line(Point),
    Cubic(Point, Point, Point),
    /// Arco di ellisse minore di mezzo giro, con l'angolo dell'asse in gradi.
    Arc {
        radii: Point,
        angle: f64,
        clockwise: bool,
        end: Point,
    },
}

impl Segment {
    pub fn end(&self) -> Point {
        match *self {
            Self::Line(p) | Self::Cubic(_, _, p) | Self::Arc { end: p, .. } => p,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Curve {
    pub start: Point,
    pub segments: Vec<Segment>,
}

impl Curve {
    pub fn reversed(&self) -> Self {
        let mut points = vec![self.start];
        points.extend(self.segments.iter().map(Segment::end));
        let segments = self
            .segments
            .iter()
            .enumerate()
            .rev()
            .map(|(i, s)| match *s {
                Segment::Line(_) => Segment::Line(points[i]),
                Segment::Cubic(a, b, _) => Segment::Cubic(b, a, points[i]),
                Segment::Arc {
                    radii,
                    angle,
                    clockwise,
                    ..
                } => Segment::Arc {
                    radii,
                    angle,
                    clockwise: !clockwise,
                    end: points[i],
                },
            })
            .collect();
        Self {
            start: points[points.len() - 1],
            segments,
        }
    }
}

/// Scarto dei campioni di un bordo netto, il caso per cui sono scritte le soglie
/// espresse in pixel. Con campioni più precisi si riducono in proporzione.
const CRISP: f64 = 0.33;
/// Angolo minimo tra due lati perché il vertice sia uno spigolo, in radianti.
const MIN_CORNER: f64 = 0.35;
/// Oltre questo angolo il contorno torna indietro: non è una punta ma
/// l'estremità di un tratto sottile.
const HAIRPIN: f64 = 2.7;
/// Distanza massima di un campione dal lato di uno spigolo, in pixel.
const ARM_REACH: f64 = 0.8;
/// Quanto due lati devono spiegare i dati meglio di una curva regolare: scarto
/// quadratico medio recuperato per campione, e rapporto minimo tra gli scarti.
const CORNER_GAIN: f64 = 0.035;
const CORNER_RATIO: f64 = 2.0;
/// Riduzione della tolleranza dove i campioni sono più precisi del pixel.
const SMOOTH_TOLERANCE: f64 = 0.45;
/// Lunghezze dei lati su cui si cercano gli spigoli, in campioni.
const ARMS: [usize; 7] = [3, 4, 6, 9, 13, 19, 28];

/// Adatta tutte le catene. Prima sposta i nodi interni dal reticolo al punto
/// d'incontro stimato, così le catene che vi arrivano restano unite.
///
/// `original` è il disegno prima delle modifiche ai colori.
pub fn fit_all(
    topology: &Topology,
    original: &Topology,
    edges: &Edges,
    width: u32,
    height: u32,
    tolerance: f64,
) -> Vec<Curve> {
    let parts = if original.chains.len() > MANY_CHAINS {
        1
    } else {
        PARTS
    };
    let strands = strands(topology, edges);
    let traced: Vec<Option<Samples>> = strands
        .iter()
        .map(|strand| {
            let chain = &strand.chain;
            let border = chain.left == OUTSIDE || chain.right == OUTSIDE;
            (!border)
                .then(|| Samples::new(edges.trace(chain), chain.ends.is_none(), tolerance, parts))
        })
        .collect();
    let meets = meetings(topology, &strands, &traced);
    let mut nodes = place_nodes(topology, &meets, width, height);
    let mut curves: Vec<Option<Curve>> = vec![None; topology.chains.len()];
    let mut samples: Vec<Option<Samples>> = topology.chains.iter().map(|_| None).collect();
    for (strand, traced) in strands.iter().zip(traced) {
        let chain = &strand.chain;
        let ends = chain
            .ends
            .map(|[a, b]| [nodes[a as usize], nodes[b as usize]]);
        if let Some(i) = strand.single() {
            curves[i] = Some(match &traced {
                Some(samples) => fit_chain(chain, samples, ends),
                None => polyline(chain, ends),
            });
            samples[i] = traced;
        } else if let Some(samples) = &traced {
            let curve = fit_free(chain, samples, ends);
            strand.split(&curve, &meets, &mut nodes, &mut curves);
        }
    }
    // Ogni catena appartiene a un filo.
    let mut curves: Vec<Curve> = curves
        .into_iter()
        .zip(&topology.chains)
        .map(|(curve, chain)| {
            curve.unwrap_or_else(|| {
                let ends = chain
                    .ends
                    .map(|[a, b]| [nodes[a as usize], nodes[b as usize]]);
                polyline(chain, ends)
            })
        })
        .collect();
    if parts > 1 {
        refine(topology, original, edges, samples, &mut curves, |chain| {
            let samples = Samples::new(edges.trace(chain), true, tolerance, parts);
            let curve = fit_chain(chain, &samples, None);
            (Some(samples), curve)
        });
    }
    curves
}

/// Bordo dell'immagine, o forma minuscola: segue esattamente il reticolo.
fn polyline(chain: &Chain, ends: Option<[Point; 2]>) -> Curve {
    let p = &chain.points;
    let last = p.len() - 1;
    let turns = |a: Vertex, b: Vertex, c: Vertex| {
        (from_vertex(b) - from_vertex(a)).cross(from_vertex(c) - from_vertex(b)) != 0.0
    };
    let mut corners: Vec<Point> = (1..last)
        .filter(|&i| turns(p[i - 1], p[i], p[i + 1]))
        .map(|i| from_vertex(p[i]))
        .collect();
    let start = match ends {
        Some([start, end]) => {
            corners.push(end);
            start
        }
        None => {
            if turns(p[last - 1], p[0], p[1]) {
                corners.push(from_vertex(p[0]));
            }
            corners[corners.len() - 1]
        }
    };
    Curve {
        start,
        segments: corners.into_iter().map(Segment::Line).collect(),
    }
}

/// Retta ai minimi quadrati, con lo scarto quadratico totale.
#[derive(Clone, Copy)]
pub struct Line {
    pub origin: Point,
    pub direction: Point,
    pub error: f64,
}

pub fn fit_line(points: impl Iterator<Item = Point> + Clone) -> Option<Line> {
    let (count, sum) = points
        .clone()
        .fold((0.0, Point::default()), |(n, s), p| (n + 1.0, s + p));
    if count < 2.0 {
        return None;
    }
    let origin = sum * (1.0 / count);
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    let (mut first, mut last) = (None, origin);
    for p in points {
        let d = p - origin;
        xx += d.x * d.x;
        xy += d.x * d.y;
        yy += d.y * d.y;
        first.get_or_insert(p);
        last = p;
    }
    let half = (xx - yy) / 2.0;
    let root = (half * half + xy * xy).sqrt();
    let largest = (xx + yy) / 2.0 + root;
    let candidate = if half > 0.0 {
        point(half + root, xy)
    } else {
        point(xy, root - half)
    };
    let mut direction = candidate.unit()?;
    if direction.dot(last - first?) < 0.0 {
        direction = direction * -1.0;
    }
    Some(Line {
        origin,
        direction,
        error: (xx + yy - largest).max(0.0),
    })
}

/// La stessa retta, resa orizzontale o verticale se ne è quasi indistinguibile.
pub fn level(line: &Line, points: impl Iterator<Item = Point> + Clone, noise: f64) -> Option<Line> {
    let d = line.direction;
    let direction = if d.x.abs() > d.y.abs() {
        point(d.x.signum(), 0.0)
    } else {
        point(0.0, d.y.signum())
    };
    let drift = d.cross(direction).abs();
    let (mut count, mut error, mut reach) = (0.0, 0.0, 0.0f64);
    for p in points {
        let offset = p - line.origin;
        count += 1.0;
        error += offset.cross(direction).powi(2);
        reach = reach.max(offset.dot(direction).abs());
    }
    (reach * drift <= noise * LEVEL_DRIFT
        && error <= line.error + noise.powi(2) * count * LEVEL_ERROR)
        .then_some(Line {
            origin: line.origin,
            direction,
            error,
        })
}

pub fn intersect(a: &Line, b: &Line) -> Option<Point> {
    let cross = a.direction.cross(b.direction);
    if cross.abs() < 0.15 {
        return None;
    }
    let t = (b.origin - a.origin).cross(b.direction) / cross;
    Some(a.origin + a.direction * t)
}

/// Campioni di una catena, con accesso ciclico se è chiusa.
pub struct Samples {
    pub points: Vec<Point>,
    closed: bool,
    pub noise: f64,
    /// Candidati per ogni parte della divisione ricorsiva.
    parts: isize,
    /// Distanza massima tra curva e campioni.
    pub tolerance: f64,
    /// Errore quadratico ammesso, in unità di rumore, e suo peso.
    spread: f64,
    weight: f64,
    /// Campioni da ignorare accanto a spigoli e nodi: la copertura vi misura
    /// l'area smussata, non la posizione di un solo lato.
    pub skip: isize,
    /// Quali campioni vengono da un lato verticale del reticolo.
    upright: Vec<bool>,
    /// Somme di `x`, `y`, `xx`, `xy`, `yy` sui campioni prima di ognuno, con
    /// le coordinate relative al primo.
    sums: Vec<[f64; 5]>,
}

impl Samples {
    fn new(trace: Trace, closed: bool, tolerance: f64, parts: isize) -> Self {
        let first = trace.points.first().copied().unwrap_or_default();
        let mut sums = Vec::with_capacity(trace.points.len() + 1);
        let mut sum = [0.0; 5];
        sums.push(sum);
        for &p in &trace.points {
            let Point { x, y } = p - first;
            let terms = [x, y, x * x, x * y, y * y];
            (0..5).for_each(|k| sum[k] += terms[k]);
            sums.push(sum);
        }
        Self {
            sums,
            points: trace.points,
            upright: trace.upright,
            closed,
            noise: trace.noise,
            parts,
            tolerance: tolerance * trace.slack * if trace.smooth { SMOOTH_TOLERANCE } else { 1.0 },
            spread: 1.0 + (SIMPLE_SPREAD - 1.0) * trace.simplicity,
            weight: ERROR_WEIGHT + (SIMPLE_WEIGHT - ERROR_WEIGHT) * trace.simplicity,
            skip: isize::from(trace.smooth),
        }
    }

    /// Quanto una soglia pensata per i bordi netti va ridotta.
    fn scale(&self) -> f64 {
        self.noise / CRISP
    }

    pub fn upright(&self, i: isize) -> bool {
        self.upright[i.rem_euclid(self.points.len() as isize) as usize]
    }

    pub fn at(&self, i: isize) -> Point {
        let n = self.points.len() as isize;
        // La divisione è lenta, e quasi mai serve.
        let i = if (0..n).contains(&i) {
            i
        } else {
            i.rem_euclid(n)
        };
        self.points[i as usize]
    }

    /// Vero se nessuna retta descrive i campioni entro lo scarto quadratico
    /// medio dato. Nel dubbio risponde falso: le somme sono arrotondate.
    fn bent(&self, from: isize, to: isize, limit: f64) -> bool {
        let n = self.points.len() as isize;
        let sum = |i: isize, k: usize| {
            self.sums[i.rem_euclid(n) as usize][k]
                + self.sums[n as usize][k] * i.div_euclid(n) as f64
        };
        let count = (to - from) as f64;
        let [x, y, xx, xy, yy] = [0, 1, 2, 3, 4].map(|k| sum(to, k) - sum(from, k));
        let (xx, xy, yy) = (xx - x * x / count, xy - x * y / count, yy - y * y / count);
        let least = (xx + yy) / 2.0 - ((xx - yy) / 2.0).hypot(xy);
        least > limit * count * 1.01 + 1e-5
    }

    pub fn range(&self, from: isize, to: isize) -> impl Iterator<Item = Point> + Clone {
        (from..to).map(|i| self.at(i))
    }
}

/// Retta che descrive il tratto iniziale o finale di una catena: la più lunga
/// che resta compatibile con il rumore del reticolo.
fn end_line(samples: &Samples, at_start: bool) -> Option<Line> {
    let skip = samples.skip as usize;
    let points = &samples.points;
    let points = if points.len() > 3 + 2 * skip {
        &points[skip..points.len() - skip]
    } else {
        points
    };
    let n = points.len();
    let at = |i: usize| points[if at_start { i } else { n - 1 - i }];
    if skip == 0 {
        // Un lato esatto seguito da una vera svolta finisce lì: oltre lo
        // spigolo la retta si inclinerebbe. Un gradino invece non basta.
        for m in 4..=12.min(n.saturating_sub(3)) {
            let side = fit_line((0..m).map(at))?;
            if side.error > 1e-9 {
                break;
            }
            if (at(m + 2) - side.origin).cross(side.direction).abs() > 2.0 {
                return Some(side);
            }
        }
    }
    (3..=12.min(n))
        .rev()
        .filter_map(|m| {
            let range = if at_start { 0..m } else { n - m..n };
            let line = fit_line(points[range].iter().copied())?;
            (line.error <= (samples.noise * 0.9).powi(2) * m as f64).then_some(line)
        })
        .next()
}

/// Distanza al quadrato dalle rette che arrivano in un nodo, in funzione dello
/// spostamento dal reticolo: coefficienti di x², xy, y², e di x e y.
#[derive(Clone, Copy)]
pub struct Meeting([f64; 5]);

impl Meeting {
    /// Un peso leggero sul reticolo decide quando le rette non bastano.
    const NONE: Self = Self([0.05, 0.0, 0.05, 0.0, 0.0]);

    fn add(&mut self, line: &Line, node: Vertex) {
        let normal = point(-line.direction.y, line.direction.x);
        let k = normal.dot(line.origin - from_vertex(node));
        let s = &mut self.0;
        s[0] += normal.x * normal.x;
        s[1] += normal.x * normal.y;
        s[2] += normal.y * normal.y;
        s[3] += normal.x * k;
        s[4] += normal.y * k;
    }

    /// A meno di una costante.
    pub fn distance(&self, shift: Point) -> f64 {
        let [xx, xy, yy, x, y] = self.0;
        let Point { x: a, y: b } = shift;
        xx * a * a + 2.0 * xy * a * b + yy * b * b - 2.0 * (x * a + y * b)
    }
}

fn meetings(topology: &Topology, strands: &[Strand], samples: &[Option<Samples>]) -> Vec<Meeting> {
    let mut meets = vec![Meeting::NONE; topology.nodes.len()];
    for (strand, samples) in strands.iter().zip(samples) {
        let (Some(ends), Some(samples)) = (strand.chain.ends, samples) else {
            continue;
        };
        for (end, at_start) in ends.into_iter().zip([true, false]) {
            if let Some(line) = end_line(samples, at_start) {
                meets[end as usize].add(&line, topology.nodes[end as usize]);
            }
        }
    }
    meets
}

fn place_nodes(topology: &Topology, meets: &[Meeting], width: u32, height: u32) -> Vec<Point> {
    topology
        .nodes
        .iter()
        .zip(meets)
        .map(|(&(x, y), &Meeting([xx, xy, yy, bx, by]))| {
            let lattice = from_vertex((x, y));
            // Sul bordo dell'immagine il nodo può solo scorrere lungo il lato.
            let shift = if x == 0 || x == width {
                point(0.0, by / yy)
            } else if y == 0 || y == height {
                point(bx / xx, 0.0)
            } else {
                let det = xx * yy - xy * xy;
                point((bx * yy - by * xy) / det, (by * xx - bx * xy) / det)
            };
            let length = shift.length();
            let moved = lattice + shift * (1.0f64.min(0.9 / length.max(1e-9)));
            point(
                moved.x.clamp(0.0, f64::from(width)),
                moved.y.clamp(0.0, f64::from(height)),
            )
        })
        .collect()
}

fn fit_chain(chain: &Chain, samples: &Samples, ends: Option<[Point; 2]>) -> Curve {
    let n = samples.points.len() as isize;
    if samples.closed && n <= if samples.skip > 0 { 5 } else { 8 } {
        return polyline(chain, ends);
    }
    if samples.closed
        && let Some(curve) = primitive::detect(samples)
    {
        return curve;
    }
    fit_free(chain, samples, ends)
}

/// Come `fit_chain`, ma senza cerchi né altre primitive.
fn fit_free(chain: &Chain, samples: &Samples, ends: Option<[Point; 2]>) -> Curve {
    let n = samples.points.len() as isize;
    if samples.closed && n <= if samples.skip > 0 { 5 } else { 8 } {
        return polyline(chain, ends);
    }
    let breaks = best_breaks(samples, ends);
    let count = breaks.len() - 1;
    let lines: Vec<Option<Line>> = breaks
        .windows(2)
        .map(|b| {
            let joints = [&b[0], &b[1]].map(|b| b.joint(samples, None, None));
            straight(samples, [&b[0], &b[1]], [&joints[0], &joints[1]])
        })
        .collect();
    // Ogni interruzione ha un punto d'arrivo e uno di partenza, diversi solo se
    // un tratto sottile finisce con un'estremità piatta.
    let joints: Vec<Joint> = (0..=count)
        .map(|i| {
            let (before, after) = if samples.closed {
                (lines[(i + count - 1) % count], lines[i % count])
            } else {
                (
                    i.checked_sub(1).and_then(|i| lines[i]),
                    lines.get(i).copied().flatten(),
                )
            };
            breaks[i].joint(samples, before, after)
        })
        .collect();
    let mut curve = Curve {
        start: joints[0].leave,
        segments: Vec::new(),
    };
    for (i, line) in lines.iter().enumerate() {
        let (from, to) = (&joints[i], &joints[i + 1]);
        if line.is_some() {
            curve.segments.push(Segment::Line(to.arrive));
        } else {
            let points = span_points(samples, &breaks[i], &breaks[i + 1]);
            let (start, end) = (from.tangent, to.tangent.map(|t| t * -1.0));
            let (c1, c2, ..) = fit_cubic(
                &points,
                from.leave,
                to.arrive,
                start,
                end,
                f64::INFINITY,
                f64::INFINITY,
            );
            curve.segments.push(Segment::Cubic(c1, c2, to.arrive));
        }
        if to.leave != to.arrive {
            curve.segments.push(Segment::Line(to.leave));
        }
    }
    straighten(&mut curve);
    if samples.skip > 0 {
        sharpen(&mut curve, samples.closed);
    }
    curve
}

/// Scarto dalla corda sotto il quale una curva è una retta, in pixel.
const FLAT: f64 = 0.05;
/// Smusso massimo di un angolo sfumato, distanza massima del vertice vero e
/// lunghezza minima dei due lati, in pixel.
const MAX_CUT: f64 = 2.0;
const MAX_TIP: f64 = 1.6;
const MIN_SIDE: f64 = 4.0;

/// Scrive come rette le curve che non se ne distinguono.
fn straighten(curve: &mut Curve) {
    let mut from = curve.start;
    for segment in &mut curve.segments {
        let to = segment.end();
        if let (Segment::Cubic(a, b, _), Some(along)) = (*segment, (to - from).unit()) {
            let length = (to - from).length();
            let near = |p: Point| (p - from).cross(along).abs() <= FLAT;
            let (s, t) = ((a - from).dot(along), (b - from).dot(along));
            if near(a) && near(b) && 0.0 <= s && s <= t && t <= length {
                *segment = Segment::Line(to);
            }
        }
        from = to;
    }
}

/// Un angolo sfumato perde i pixel della punta e sembra smussato: due lati
/// lunghi separati da un tratto minuscolo si prolungano fino a incontrarsi.
fn sharpen(curve: &mut Curve, closed: bool) {
    let mut i = 0;
    while i < curve.segments.len() {
        let n = curve.segments.len();
        if n < 4 || (!closed && (i == 0 || i + 1 == n)) {
            i += 1;
            continue;
        }
        let end = |k: usize| curve.segments[k % n].end();
        let line = |k: usize| matches!(curve.segments[k % n], Segment::Line(_));
        let before = if i >= 2 || closed {
            end(i + n - 2)
        } else {
            curve.start
        };
        let (a, b, after) = (end(i + n - 1), end(i), end(i + 1));
        let vertex = || {
            if !(line(i + n - 1) && line(i) && line(i + 1)) || (b - a).length() > MAX_CUT {
                return None;
            }
            let arm = |from: Point, to: Point| {
                let direction = (to - from)
                    .unit()
                    .filter(|_| (to - from).length() >= MIN_SIDE)?;
                Some(Line {
                    origin: from,
                    direction,
                    error: 0.0,
                })
            };
            let (first, second) = (arm(before, a)?, arm(b, after)?);
            let vertex = intersect(&first, &second)?;
            let ahead = (vertex - a).dot(first.direction) >= 0.0
                && (b - vertex).dot(second.direction) >= 0.0;
            (ahead && (vertex - a).length().max((vertex - b).length()) <= MAX_TIP).then_some(vertex)
        };
        let Some(vertex) = vertex() else {
            i += 1;
            continue;
        };
        curve.segments[(i + n - 1) % n] = Segment::Line(vertex);
        curve.segments.remove(i);
        if closed {
            curve.start = curve.segments[curve.segments.len() - 1].end();
        }
    }
}

/// Punto in cui un tratto può finire e cominciarne un altro.
#[derive(Clone, Copy)]
struct Break {
    /// Tra i campioni `at - 1` e `at`.
    at: isize,
    kind: Kind,
}

#[derive(Clone, Copy)]
enum Kind {
    /// Nodo tra più regioni, già collocato.
    Node(Point),
    Corner(Corner),
    /// La curva prosegue con la stessa tangente.
    Smooth(Point, Point),
}

struct Joint {
    arrive: Point,
    leave: Point,
    /// Direzione di marcia, se è imposta.
    tangent: Option<Point>,
}

impl Break {
    fn joint(&self, samples: &Samples, before: Option<Line>, after: Option<Line>) -> Joint {
        match self.kind {
            Kind::Node(p) => Joint {
                arrive: p,
                leave: p,
                tangent: None,
            },
            Kind::Corner(corner) => {
                let [arrive, leave] = corner.locate(samples, before, after);
                Joint {
                    arrive,
                    leave,
                    tangent: None,
                }
            }
            Kind::Smooth(p, tangent) => {
                // Accanto a una retta la curva deve partire dalla retta.
                let line = [before, after]
                    .into_iter()
                    .flatten()
                    .find(|l| l.direction != Point::default());
                let (p, tangent) = line.map_or((p, tangent), |l| {
                    let along = (p - l.origin).dot(l.direction);
                    (l.origin + l.direction * along, l.direction)
                });
                Joint {
                    arrive: p,
                    leave: p,
                    tangent: Some(tangent),
                }
            }
        }
    }

    fn moved(&self, by: isize) -> Self {
        Self {
            at: self.at + by,
            kind: self.kind,
        }
    }
}

/// Campioni utili tra due interruzioni.
fn span_points(samples: &Samples, a: &Break, b: &Break) -> Vec<Point> {
    let skip = |k: &Break| {
        if b.at - a.at > 4 && !matches!(k.kind, Kind::Smooth(..)) {
            samples.skip
        } else {
            0
        }
    };
    samples.range(a.at + skip(a), b.at - skip(b)).collect()
}

/// Costo di un segmento, di una curva e di uno spigolo; peso dello scarto
/// quadratico, in unità di rumore; costo di un tratto fuori tolleranza.
const LINE_COST: f64 = 1.0;
const CUBIC_COST: f64 = 1.2;
const CORNER_COST: f64 = 0.5;
const ERROR_WEIGHT: f64 = 0.05;
/// Semplificando, peso dello scarto ed errore quadratico ammesso.
const SIMPLE_WEIGHT: f64 = 0.01;
const SIMPLE_SPREAD: f64 = 3.0;
const MISFIT_COST: f64 = 1.0;
/// Costo di una curva tirata attorno a uno spigolo certo: la retta e lo spigolo
/// che farebbe risparmiare. Certo vuol dire che lo scarto dei lati è una
/// piccola parte di quello ammesso.
const SKIP_COST: f64 = LINE_COST + CORNER_COST;
const EXACT: f64 = 0.01;
/// Svolta minima di uno spigolo certo: su una curva a bordi netti si trovano
/// tratti esatti a 45 gradi.
const SHARP: f64 = 1.2;
/// Seno dell'angolo entro cui una retta prosegue una curva.
const SAME_DIRECTION: f64 = 0.05;
/// Candidati per ogni parte della divisione ricorsiva. Con moltissime catene
/// l'immagine è quasi solo rumore: non serve cercare la curva migliore, né
/// verificare le forme piccole.
const PARTS: isize = 3;
const MANY_CHAINS: usize = 100_000;
/// Distanza minima tra due candidati senza spigolo, in campioni.
const SPACING: isize = 2;
/// Dopo questi fallimenti di seguito, per ogni parte oltre la prima, non si
/// allunga più un tratto.
const FAILURES: isize = 3;
/// Una retta si raddrizza se agli estremi si sposta di questa frazione del
/// rumore, e se lo scarto quadratico medio cresce al massimo di tanto.
const LEVEL_DRIFT: f64 = 0.7;
const LEVEL_ERROR: f64 = 0.3;

/// Interruzioni che descrivono la catena con meno segmenti ed errore minore,
/// scelte insieme con la programmazione dinamica. In una catena chiusa la prima
/// è ripetuta in fondo.
fn best_breaks(samples: &Samples, ends: Option<[Point; 2]>) -> Vec<Break> {
    let n = samples.points.len() as isize;
    match ends {
        Some([start, end]) => {
            let node = |at, p| Break {
                at,
                kind: Kind::Node(p),
            };
            let mut all = vec![node(0, start), node(n, end)];
            // Due tratti costano almeno due segmenti: se uno solo costa meno, non
            // serve cercare altro.
            let joints = [0, 1].map(|i: usize| all[i].joint(samples, None, None));
            let whole = span_cost(
                samples,
                [&all[0], &all[1]],
                [&joints[0], &joints[1]],
                false,
                0.0,
                2.0 * LINE_COST,
            );
            let hasty = samples.parts == 1 && n < 12;
            let enough = || {
                whole.is_some_and(|cost| cost <= 2.0 * LINE_COST)
                    && (straight(samples, [&all[0], &all[1]], [&joints[0], &joints[1]]).is_some()
                        || !find_corners(samples).iter().any(|c| c.exact))
            };
            if hasty || enough() {
                return all;
            }
            let inner = candidates(samples).into_iter();
            all.splice(1..1, inner.filter(|b| b.at > 0 && b.at < n));
            shortest(samples, &all).0
        }
        None => {
            let candidates = candidates(samples);
            // Il giro deve cominciare da un'interruzione: si prova dalla prima
            // e poi da una di quelle scelte, lontana dall'inizio.
            let around = |first: usize| {
                let turn = candidates[first..].iter().copied();
                let rest = candidates[..=first].iter().map(|b| b.moved(n));
                shortest(samples, &turn.chain(rest).collect::<Vec<_>>())
            };
            let (breaks, cost) = around(0);
            let middle = breaks[breaks.len() / 2].at.rem_euclid(n);
            let wanted = &breaks[breaks.len() / 2];
            let again = candidates.iter().position(|b| {
                b.at == middle
                    && matches!(b.kind, Kind::Corner(_)) == matches!(wanted.kind, Kind::Corner(_))
            });
            match again.map(around) {
                Some((better, lower)) if lower < cost => better,
                _ => breaks,
            }
        }
    }
}

/// Cammino di costo minimo dalla prima all'ultima interruzione.
fn shortest(samples: &Samples, all: &[Break]) -> (Vec<Break>, f64) {
    let last = all.len() - 1;
    let mut best = vec![(f64::INFINITY, 0usize); all.len()];
    best[0].0 = 0.0;
    let joints: Vec<Joint> = all.iter().map(|b| b.joint(samples, None, None)).collect();
    let exact: Vec<isize> = all
        .iter()
        .filter(|b| matches!(b.kind, Kind::Corner(c) if c.exact))
        .map(|b| b.at)
        .collect();
    for i in 0..last {
        let mut failures = 0;
        for j in i + 1..=last {
            if all[j].at <= all[i].at {
                continue;
            }
            // Un giro non può essere una sola curva.
            if samples.closed && i == 0 && j == last {
                break;
            }
            // Nemmeno il tratto più economico migliorerebbe questo punto.
            if best[i].0 + LINE_COST >= best[j].0 {
                continue;
            }
            let short = all[j].at - all[i].at < 8;
            let next = all[i..j]
                .iter()
                .all(|b| b.at == all[i].at || b.at == all[j].at);
            let inside = all[i].at + 1..all[j].at;
            let skipped = exact.iter().filter(|at| inside.contains(at)).count();
            match span_cost(
                samples,
                [&all[i], &all[j]],
                [&joints[i], &joints[j]],
                next,
                skipped as f64 * SKIP_COST,
                best[j].0 - best[i].0,
            ) {
                Some(cost) => {
                    failures = 0;
                    let corner = match all[j].kind {
                        Kind::Corner(_) => CORNER_COST,
                        _ => 0.0,
                    };
                    let total = best[i].0 + cost + corner;
                    if total < best[j].0 {
                        best[j] = (total, i);
                    }
                }
                None if short => {}
                None => {
                    failures += 1;
                    if failures > FAILURES * (samples.parts - 1) {
                        break;
                    }
                }
            }
        }
    }
    let mut path = vec![all[last]];
    let mut at = last;
    while at > 0 {
        at = best[at].1;
        path.push(all[at]);
    }
    path.reverse();
    (path, best[last].0)
}

/// Il tratto è una retta, e prosegue le tangenti imposte ai suoi estremi.
fn straight(samples: &Samples, [a, b]: [&Break; 2], [from, to]: [&Joint; 2]) -> Option<Line> {
    Span::new(samples, a.at, b.at).straight.filter(|line| {
        [from, to].into_iter().all(|joint| {
            joint.tangent.is_none_or(|t| {
                line.direction == Point::default()
                    || (t.cross(line.direction).abs() < SAME_DIRECTION
                        && t.dot(line.direction) > 0.0)
            })
        })
    })
}

/// Costo di un tratto, o `None` se è fuori tolleranza. `skipped` è quello degli
/// spigoli certi che una curva scavalcherebbe. Oltre `useful` il valore
/// esatto non serve.
fn span_cost(
    samples: &Samples,
    [a, b]: [&Break; 2],
    [from, to]: [&Joint; 2],
    next: bool,
    skipped: f64,
    useful: f64,
) -> Option<f64> {
    let unit = samples.noise.powi(2);
    if let Some(line) = straight(samples, [a, b], [from, to]) {
        return Some(LINE_COST + samples.weight * line.error / unit);
    }
    let mut points = span_points(samples, a, b);
    let full = points.len();
    if full > 64 {
        points = (0..64).map(|i| points[i * full / 64]).collect();
    }
    let end = to.tangent.map(|t| t * -1.0);
    // I tratti corti e quelli tra candidati vicini sono sempre possibili: così
    // una soluzione esiste sempre.
    let forced = full < 8 || next;
    let scale = full as f64 / points.len().max(1) as f64;
    let allowed = samples.spread * unit * points.len() as f64;
    let affordable = ((useful - CUBIC_COST - skipped) / samples.weight * unit / scale).max(0.0);
    let limit = if forced {
        affordable
    } else {
        affordable.min(allowed)
    };
    // Oltre, il tratto è escluso o costa più di `useful`: non serve sapere quanto.
    let hopeless = if forced {
        limit * 4.0
    } else {
        allowed.max(limit * 4.0)
    };
    let (_, _, worst, error, _) = fit_cubic(
        &points,
        from.leave,
        to.arrive,
        from.tangent,
        end,
        limit,
        hopeless,
    );
    let accepted = worst <= samples.tolerance && error <= allowed;
    let penalty = if accepted {
        0.0
    } else {
        MISFIT_COST * if full < 8 { 1.0 } else { 3.0 }
    };
    (accepted || forced)
        .then_some(CUBIC_COST + skipped + penalty + samples.weight * error * scale / unit)
}

/// Possibili interruzioni, in ordine: gli spigoli plausibili e punti intermedi
/// più fitti dove una divisione ricorsiva ne avrebbe bisogno.
fn candidates(samples: &Samples) -> Vec<Break> {
    let n = samples.points.len() as isize;
    let mut out: Vec<Break> = find_corners(samples)
        .into_iter()
        .map(|c| Break {
            at: c.after,
            kind: Kind::Corner(c),
        })
        .collect();
    let mut cuts: Vec<isize> = Vec::new();
    let edges: Vec<isize> = if out.is_empty() || !samples.closed {
        let mut e = vec![0];
        e.extend(out.iter().map(|b| b.at));
        e.push(n);
        e
    } else {
        let mut e: Vec<isize> = out.iter().map(|b| b.at).collect();
        e.push(e[0] + n);
        e
    };
    for pair in edges.windows(2) {
        subdivide(samples, pair[0], pair[1], &mut cuts);
        cuts.push(pair[1]);
    }
    if out.is_empty() && samples.closed {
        cuts.push(0);
    }
    cuts.iter_mut().for_each(|c| *c = c.rem_euclid(n));
    cuts.sort_unstable();
    cuts.dedup();
    let parts = samples.parts;
    let mut extra: Vec<isize> = Vec::new();
    for (i, &a) in cuts.iter().enumerate() {
        let b = if i + 1 < cuts.len() {
            cuts[i + 1]
        } else if samples.closed {
            cuts[0] + n
        } else {
            n
        };
        extra.extend((0..parts).map(|k| (a + (b - a) * k / parts).rem_euclid(n)));
    }
    extra.sort_unstable();
    // Interruzioni più vicine di così sono indistinguibili.
    let mut last = isize::MIN / 2;
    extra.retain(|&at| {
        let far = at - last >= SPACING * (1 + isize::from(parts == 1));
        if far {
            last = at;
        }
        far
    });
    let exact: Vec<isize> = out
        .iter()
        .filter(|b| matches!(b.kind, Kind::Corner(c) if c.exact))
        .map(|b| b.at)
        .collect();
    for at in extra {
        // Uno spigolo certo non può essere un passaggio liscio.
        if exact.contains(&at) {
            continue;
        }
        if !samples.closed && (at < 2 || at > n - 2) {
            continue;
        }
        let (p, tangent) = frame_at(samples, at);
        out.push(Break {
            at,
            kind: Kind::Smooth(p, tangent),
        });
    }
    out.sort_by_key(|b| (b.at, matches!(b.kind, Kind::Smooth(..))));
    out
}

/// Punto e direzione del bordo tra i campioni `at - 1` e `at`.
fn frame_at(samples: &Samples, at: isize) -> (Point, Point) {
    let n = samples.points.len() as isize;
    let (low, high) = if samples.closed {
        let reach = (n / 2).min(14);
        (at - reach, at + reach + 1)
    } else {
        ((at - 14).max(0), (at + 15).min(n))
    };
    let window: Vec<Point> = samples.range(low, high).collect();
    local_frame(&window, (at - low) as usize, samples.noise)
}

/// Divide un tratto finché ogni parte è una sola cubica: serve a sapere dove la
/// forma ha più dettagli.
fn subdivide(samples: &Samples, from: isize, to: isize, out: &mut Vec<isize>) {
    let count = to - from;
    if count < 8 {
        return;
    }
    let step = (count / 64).max(1);
    let points: Vec<Point> = (0..count / step)
        .map(|i| samples.at(from + i * step))
        .collect();
    let limit = samples.spread * samples.noise.powi(2) * points.len() as f64;
    let ends = (samples.at(from), samples.at(to - 1));
    let (_, _, worst, error, position) =
        fit_cubic(&points, ends.0, ends.1, None, None, limit, f64::INFINITY);
    if worst <= samples.tolerance && error <= limit {
        return;
    }
    let margin = (count / 4).max(3);
    let split = from + (position as isize * step).clamp(margin, count - margin);
    subdivide(samples, from, split, out);
    out.push(split);
    subdivide(samples, split, to, out);
}

struct Span {
    /// Presente se il tratto è un unico segmento.
    straight: Option<Line>,
}

impl Span {
    fn new(samples: &Samples, from: isize, to: isize) -> Self {
        let points = samples.range(from, to);
        let straight = match to - from {
            // Con uno o due campioni ogni curva è indistinguibile da una retta.
            ..=1 => Some(Line {
                origin: samples.at(from),
                direction: Point::default(),
                error: 0.0,
            }),
            count => {
                // Lo spigolo può essere fuori posto di un campione o due: gli
                // estremi non partecipano, ma non devono allontanarsi troppo.
                let skip = if count > 3 { samples.skip } else { 0 };
                let trim = (count / 8).min(2).max(skip);
                let allowed = samples.noise.powi(2);
                if samples.bent(from + trim, to - trim, allowed) {
                    return Self { straight: None };
                }
                let core = samples.range(from + trim, to - trim);
                let count = (count - 2 * trim) as f64;
                let fits = |line: &Line| {
                    let near = |p: Point, limit: f64| {
                        (p - line.origin).cross(line.direction).abs() <= limit
                    };
                    line.error <= allowed * count
                        && core.clone().all(|p| near(p, samples.tolerance))
                        && points.clone().all(|p| near(p, samples.tolerance * 2.5))
                };
                fit_line(core.clone()).filter(fits).map(|line| {
                    level(&line, core.clone(), samples.noise)
                        .filter(fits)
                        .unwrap_or(line)
                })
            }
        };
        Self { straight }
    }
}

/// Spigolo tra i campioni `after - 1` e `after`.
#[derive(Clone, Copy)]
struct Corner {
    after: isize,
    before_arm: Line,
    after_arm: Line,
    /// I due lati sono dritti senza alcun dubbio. Succede solo con i bordi
    /// netti: un angolo sfumato è sempre smussato.
    exact: bool,
}

impl Corner {
    /// Incrocio dei due lati, molto più preciso del vertice del reticolo.
    /// Restituisce il punto in cui finisce il primo lato e quello in cui
    /// comincia il secondo.
    fn locate(&self, samples: &Samples, before: Option<Line>, after: Option<Line>) -> [Point; 2] {
        let usable = |line: Option<Line>, arm: Line| {
            line.filter(|l| l.direction != Point::default())
                .unwrap_or(arm)
        };
        let (a, b) = (
            usable(before, self.before_arm),
            usable(after, self.after_arm),
        );
        let middle = (samples.at(self.after - 1) + samples.at(self.after)) * 0.5;
        let turn = angle_between(&a, &b);
        if turn > HAIRPIN {
            // Estremità di un tratto sottile: i due lati sono quasi paralleli e
            // si chiudono dove finiscono i pixel.
            let along = (a.direction - b.direction).unit().unwrap_or(a.direction);
            let tip = samples
                .range(self.after - 3, self.after + 3)
                .map(|p| (p - middle).dot(along))
                .fold(0.0, f64::max);
            let end = |line: &Line| {
                let t = (middle + along * tip - line.origin).dot(along) / line.direction.dot(along);
                line.origin + line.direction * t
            };
            return [end(&a), end(&b)];
        }
        // Una punta acuta perde i pixel in cui è più stretta di uno: l'incrocio
        // può stare tanto più fuori quanto più l'angolo è chiuso. Se i lati sono
        // rette intere, l'incrocio è più affidabile della posizione dello
        // spigolo tra i campioni.
        let whole = [before, after]
            .iter()
            .all(|l| l.is_some_and(|l| l.direction != Point::default()));
        let slack = if whole { 2.0 } else { 0.9 };
        let reach = slack + 0.6 * (turn / 2.0).tan();
        let vertex = intersect(&a, &b)
            .filter(|p| (*p - middle).length() <= reach)
            .unwrap_or(middle);
        [vertex; 2]
    }
}

fn angle_between(a: &Line, b: &Line) -> f64 {
    a.direction
        .cross(b.direction)
        .atan2(a.direction.dot(b.direction))
        .abs()
}

/// Cerca i punti in cui due rette spiegano i dati molto meglio di una curva
/// regolare, a più scale, e tiene i più netti.
fn find_corners(samples: &Samples) -> Vec<Corner> {
    let n = samples.points.len() as isize;
    let scale = samples.scale();
    let reach = ARM_REACH * scale;
    let mut found: Vec<(f64, isize, Corner)> = Vec::new();
    for arm in ARMS {
        let k = arm as isize;
        if 2 * k > n || (samples.closed && 2 * k > n * 2 / 3) {
            break;
        }
        let positions = if samples.closed { 0..n } else { k..n - k + 1 };
        for after in positions {
            let skip = if k > 3 { samples.skip } else { 0 };
            let (Some(a), Some(b)) = (
                fit_line(samples.range(after - k, after - skip)),
                fit_line(samples.range(after + skip, after + k)),
            ) else {
                continue;
            };
            let angle = angle_between(&a, &b);
            let limit = (samples.noise * 0.95).powi(2) * (k - skip) as f64;
            if angle < MIN_CORNER || a.error > limit || b.error > limit {
                continue;
            }
            let smooth = cubic_error(samples.range(after - k, after + k));
            let lines = a.error + b.error;
            // Scarto per campione oltre quello dovuto al reticolo.
            let gain = (smooth - lines) / (2 * k) as f64;
            let near = |line: &Line, from: isize| {
                samples
                    .range(from, from + k - skip)
                    .all(|p| (p - line.origin).cross(line.direction).abs() <= reach)
            };
            if gain > CORNER_GAIN * scale * scale
                && smooth > CORNER_RATIO * lines
                && near(&a, after - k)
                && near(&b, after + skip)
            {
                let corner = Corner {
                    after,
                    before_arm: a,
                    after_arm: b,
                    exact: samples.skip == 0
                        && angle > SHARP
                        && a.error.max(b.error) <= limit * EXACT,
                };
                found.push((gain, k, corner));
            }
        }
    }
    found.sort_by(|a, b| {
        let exact = b.2.exact.cmp(&a.2.exact);
        exact
            .then(b.0.total_cmp(&a.0))
            .then(a.2.after.cmp(&b.2.after))
    });
    // Basta confrontarsi con gli spigoli già scelti più vicini sui due lati.
    let mut kept: BTreeMap<isize, Corner> = BTreeMap::new();
    for (_, k, corner) in found {
        let at = corner.after;
        let before = kept.range(..=at).next_back().map(|(p, _)| at - p);
        let after = kept.range(at..).next().map(|(p, _)| p - at);
        let (wrapped_before, wrapped_after) = if samples.closed {
            (
                kept.last_key_value().map(|(p, _)| (at + n - p).abs()),
                kept.first_key_value().map(|(p, _)| (p + n - at).abs()),
            )
        } else {
            (None, None)
        };
        let gap = [before, after, wrapped_before, wrapped_after]
            .into_iter()
            .flatten()
            .min();
        if gap.is_none_or(|gap| gap >= 2.max(k * 3 / 10)) {
            kept.insert(at, corner);
        }
    }
    kept.into_values().collect()
}

/// Scarto quadratico della migliore cubica parametrica, in x e in y, rispetto
/// alla lunghezza della corda. Le quattro funzioni di base sono
/// ortogonalizzate sui campioni.
fn cubic_error(points: impl Iterator<Item = Point>) -> f64 {
    let points: Vec<Point> = points.collect();
    let (t, _) = chord_parameters(&points);
    let mut residual = points;
    let mut basis: Vec<Vec<f64>> = Vec::with_capacity(4);
    for degree in 0..4 {
        let mut v: Vec<f64> = t.iter().map(|t| (2.0 * t - 1.0).powi(degree)).collect();
        for b in &basis {
            let k: f64 = v.iter().zip(b).map(|(v, b)| v * b).sum();
            v.iter_mut().zip(b).for_each(|(v, b)| *v -= k * b);
        }
        let norm = v.iter().map(|v| v * v).sum::<f64>().sqrt();
        if norm < 1e-9 {
            continue;
        }
        v.iter_mut().for_each(|v| *v /= norm);
        let k = residual
            .iter()
            .zip(&v)
            .fold(Point::default(), |k, (p, v)| k + *p * *v);
        residual
            .iter_mut()
            .zip(&v)
            .for_each(|(p, v)| *p = *p - k * *v);
        basis.push(v);
    }
    residual.iter().map(|p| p.dot(*p)).sum()
}

/// Parametri tra 0 e 1 proporzionali alla lunghezza percorsa, e lunghezza totale.
fn chord_parameters(points: &[Point]) -> (Vec<f64>, f64) {
    let mut total = 0.0;
    let mut out = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            total += (*p - points[i - 1]).length();
        }
        out.push(total);
    }
    if total > 0.0 {
        out.iter_mut().for_each(|t| *t /= total);
    }
    (out, total)
}

/// Posizione e direzione del bordo vicino a un campione, stimate con una
/// parabola locale. La finestra è la più ampia compatibile con il rumore.
fn local_frame(points: &[Point], i: usize, noise: f64) -> (Point, Point) {
    let reach = i.min(points.len() - 1 - i).min(14);
    let mut best = None;
    for m in 2..=reach {
        let window = &points[i - m..=i + m];
        let Some((value, slope, error)) = parabola(window) else {
            break;
        };
        if m > 4 && error > noise.powi(2) * window.len() as f64 {
            break;
        }
        if let Some(direction) = slope.unit() {
            best = Some((value, direction));
        }
    }
    best.unwrap_or_else(|| {
        let (a, b) = (
            points[i.saturating_sub(1)],
            points[(i + 1).min(points.len() - 1)],
        );
        (points[i], (b - a).unit().unwrap_or(point(1.0, 0.0)))
    })
}

/// Parabola parametrica sui campioni equispaziati di una finestra dispari:
/// valore e derivata al centro, e scarto quadratico.
fn parabola(window: &[Point]) -> Option<(Point, Point, f64)> {
    let center = (window.len() / 2) as f64;
    let (mut s2, mut s4) = (0.0, 0.0);
    let (mut p0, mut p1, mut p2) = (Point::default(), Point::default(), Point::default());
    for (i, p) in window.iter().enumerate() {
        let u = i as f64 - center;
        s2 += u * u;
        s4 += u.powi(4);
        p0 = p0 + *p;
        p1 = p1 + *p * u;
        p2 = p2 + *p * (u * u);
    }
    let n = window.len() as f64;
    let det = n * s4 - s2 * s2;
    if det <= 0.0 {
        return None;
    }
    let a = (p0 * s4 - p2 * s2) * (1.0 / det);
    let b = p1 * (1.0 / s2);
    let c = (p2 * n - p0 * s2) * (1.0 / det);
    // Conta solo la distanza perpendicolare: lungo il bordo i campioni non sono
    // equispaziati.
    let error = window
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let u = i as f64 - center;
            let tangent = (b + c * (2.0 * u)).unit().unwrap_or_default();
            (*p - (a + b * u + c * (u * u))).cross(tangent).powi(2)
        })
        .sum();
    Some((a, b, error))
}

pub fn bezier([p0, p1, p2, p3]: [Point; 4], t: f64) -> (Point, Point, Point) {
    let s = 1.0 - t;
    let value =
        p0 * (s * s * s) + p1 * (3.0 * s * s * t) + p2 * (3.0 * s * t * t) + p3 * (t * t * t);
    let first = ((p1 - p0) * (s * s) + (p2 - p1) * (2.0 * s * t) + (p3 - p2) * (t * t)) * 3.0;
    let second = ((p2 - p1 * 2.0 + p0) * s + (p3 - p2 * 2.0 + p1) * t) * 6.0;
    (value, first, second)
}

/// Minimi quadrati sui punti di controllo interni, con riparametrizzazione di
/// Newton. Restituisce i controlli, lo scarto massimo, quello quadratico totale
/// e l'indice del campione peggiore. Si ferma prima se lo scarto è molto oltre
/// `limit`; oltre `hopeless`, almeno quattro volte tanto, non finisce di misurarlo.
pub fn fit_cubic(
    points: &[Point],
    from: Point,
    to: Point,
    start: Option<Point>,
    end: Option<Point>,
    limit: f64,
    hopeless: f64,
) -> (Point, Point, f64, f64, usize) {
    let mut all = Vec::with_capacity(points.len() + 2);
    all.push(from);
    all.extend_from_slice(points);
    all.push(to);
    let (mut t, length) = chord_parameters(&all);
    let mut best: Option<(Point, Point, f64, f64, usize)> = None;
    for _ in 0..6 {
        let (c1, c2) = solve_controls(points, &t[1..], from, to, start, end, length);
        let curve = [from, c1, c2, to];
        let (mut worst, mut total, mut position) = (0.0, 0.0, points.len() / 2);
        for (i, (p, t)) in points.iter().zip(&mut t[1..]).enumerate() {
            let (value, first, second) = bezier(curve, *t);
            let gap = value - *p;
            let slope = first.dot(first) + gap.dot(second);
            if slope > 1e-9 {
                *t = (*t - gap.dot(first) / slope).clamp(0.0, 1.0);
            }
            let moved = bezier(curve, *t).0 - *p;
            let distance = moved.dot(moved).min(gap.dot(gap)).sqrt();
            total += distance * distance;
            if distance > worst {
                (worst, position) = (distance, i);
            }
            if total > hopeless {
                break;
            }
        }
        let before = best.map_or(f64::INFINITY, |b| b.3);
        if total < before {
            best = Some((c1, c2, worst, total, position));
        }
        // I passi successivi non cambierebbero più nulla, o non basterebbero.
        if total > before * 0.98 || total > limit * 4.0 {
            break;
        }
    }
    best.unwrap_or((from, to, 0.0, 0.0, 0))
}

fn solve_controls(
    points: &[Point],
    t: &[f64],
    from: Point,
    to: Point,
    start: Option<Point>,
    end: Option<Point>,
    length: f64,
) -> (Point, Point) {
    // Ogni incognita sposta uno dei due controlli lungo una direzione.
    let mut unknowns = [Point::default(); 4];
    let mut n = 0;
    let mut add = |fixed: Option<Point>| {
        let axes = [fixed.unwrap_or(point(1.0, 0.0)), point(0.0, 1.0)];
        for &axis in &axes[..if fixed.is_some() { 1 } else { 2 }] {
            unknowns[n] = axis;
            n += 1;
        }
        n
    };
    let split = add(start);
    let n = add(end);
    // Un'attrazione debole verso i terzi della corda evita soluzioni degeneri
    // quando i campioni sono pochi.
    let third = length / 3.0;
    let chord = (to - from) * (1.0 / 3.0);
    let prior = |i: usize| match (i < split, if i < split { start } else { end }) {
        (_, Some(_)) => third,
        (true, None) => chord.dot(unknowns[i]),
        (false, None) => -chord.dot(unknowns[i]),
    };
    let pull = if points.len() < 8 { 0.03 } else { 1e-3 };
    let mut matrix = [[0.0f64; 5]; 4];
    for (i, row) in matrix.iter_mut().enumerate().take(n) {
        row[i] = pull;
        row[4] = pull * prior(i);
    }
    let side = [0, 1, 2, 3].map(|i| usize::from(i >= split));
    let dots = unknowns.map(|a| unknowns.map(|b| a.dot(b)));
    for (p, &t) in points.iter().zip(t) {
        let s = 1.0 - t;
        let (b1, b2) = (3.0 * s * s * t, 3.0 * s * t * t);
        let base = from * (s * s * s + b1) + to * (t * t * t + b2);
        let gap = *p - base;
        // La matrice è simmetrica: basta metà.
        let products = [b1 * b1, b1 * b2, b2 * b2];
        for i in 0..n {
            for j in i..n {
                matrix[i][j] += products[side[i] + side[j]] * dots[i][j];
            }
            matrix[i][4] += [b1, b2][side[i]] * gap.dot(unknowns[i]);
        }
    }
    for i in 0..n {
        for j in 0..i {
            matrix[i][j] = matrix[j][i];
        }
    }
    let solution = solve(matrix, n);
    let offset = |range: std::ops::Range<usize>, fixed: Option<Point>| {
        let mut offset = Point::default();
        for i in range {
            offset = offset + unknowns[i] * solution[i];
        }
        let size = offset.length();
        match fixed {
            // La tangente non può invertirsi né la maniglia superare il tratto.
            Some(d) if offset.dot(d) <= 0.05 * length => d * (0.05 * length),
            _ if size > length => offset * (length / size),
            _ => offset,
        }
    };
    (from + offset(0..split, start), to + offset(split..n, end))
}

/// Eliminazione di Gauss con pivot su un sistema di `n` equazioni; i termini
/// noti sono nell'ultima colonna.
fn solve(mut m: [[f64; 5]; 4], n: usize) -> [f64; 4] {
    for column in 0..n {
        let pivot = (column..n)
            .max_by(|&a, &b| m[a][column].abs().total_cmp(&m[b][column].abs()))
            .unwrap_or(column);
        m.swap(column, pivot);
        if m[column][column].abs() < 1e-12 {
            continue;
        }
        let top = m[column];
        for row in m.iter_mut().take(n).skip(column + 1) {
            let k = row[column] / top[column];
            row.iter_mut().zip(top).for_each(|(v, t)| *v -= k * t);
        }
    }
    let mut out = [0.0; 4];
    for i in (0..n).rev() {
        let rest: f64 = (i + 1..n).map(|j| m[i][j] * out[j]).sum();
        if m[i][i].abs() >= 1e-12 {
            out[i] = (m[i][4] - rest) / m[i][i];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Indexed;
    use crate::{regions, topology};

    /// Rasterizza una forma campionando il centro dei pixel e restituisce la
    /// curva del suo contorno.
    fn trace(side: usize, inside: impl Fn(Point) -> bool) -> Curve {
        let pixels = (0..side * side)
            .map(|i| {
                let p = point((i % side) as f64 + 0.5, (i / side) as f64 + 0.5);
                u16::from(inside(p))
            })
            .collect();
        let palette = vec![[255; 4], [0, 0, 0, 255]];
        let mut indexed = Indexed { palette, pixels };
        let regions = regions::segment(&mut indexed, side, side, 1);
        let map = topology::build(&regions);
        assert_eq!(map.chains.len(), 2);
        let side = side as u32;
        {
            let pixels = vec![[0.0; 4]; (side * side) as usize];
            let edges = Edges::new(&pixels, &indexed.palette, &regions, 0.0);
            fit_all(&map, &map, &edges, side, side, 0.6)
        }
        .remove(1)
    }

    fn flatten(curve: &Curve) -> Vec<Point> {
        let mut out = Vec::new();
        let mut from = curve.start;
        for s in &curve.segments {
            let points = match *s {
                Segment::Line(p) => [
                    from,
                    from + (p - from) * (1.0 / 3.0),
                    from + (p - from) * (2.0 / 3.0),
                    p,
                ],
                Segment::Cubic(a, b, p) => [from, a, b, p],
                Segment::Arc {
                    radii, angle, end, ..
                } => {
                    // Quarto di cerchio: basta per le prove.
                    assert!(radii.x == radii.y && angle == 0.0);
                    let chord = end - from;
                    let side = if matches!(
                        s,
                        Segment::Arc {
                            clockwise: true,
                            ..
                        }
                    ) {
                        1.0
                    } else {
                        -1.0
                    };
                    let out = point(chord.y, -chord.x) * side;
                    let k = 0.552_284_75 / 2.0;
                    let turn = |d: Point, e: Point| (d + e) * k;
                    [
                        from,
                        from + turn(chord, out),
                        end + turn(chord * -1.0, out),
                        end,
                    ]
                }
            };
            out.extend((0..32).map(|i| bezier(points, f64::from(i) / 32.0).0));
            from = s.end();
        }
        out
    }

    #[test]
    fn a_line_is_never_ruled_out_by_the_sums() {
        // Lontano dall'origine le somme sono meno precise.
        let wave = |i: usize| point(9000.0 + i as f64, 8000.0 + (i as f64 / 9.0).sin());
        let points: Vec<Point> = (0..80).map(wave).collect();
        let trace = Trace {
            upright: vec![false; points.len()],
            points,
            noise: 0.1,
            slack: 1.0,
            simplicity: 0.0,
            smooth: false,
        };
        let samples = Samples::new(trace, true, 1.0, PARTS);
        let mut bent = 0;
        for (from, count) in (0..80).flat_map(|from| (2..80).map(move |count| (from, count))) {
            let line = fit_line(samples.range(from, from + count)).unwrap();
            let limit = 0.01;
            if samples.bent(from, from + count, limit) {
                bent += 1;
                assert!(line.error > limit * count as f64);
            } else {
                assert!(line.error < limit * count as f64 * 1.02 + 2e-5);
            }
        }
        assert!(bent > 1000, "{bent}");
    }

    #[test]
    fn circles_are_smooth_and_accurate() {
        for radius in [5.3, 9.1, 17.4, 40.2, 97.7] {
            let side = (radius * 2.0) as usize + 8;
            let center = point(radius + 3.4, radius + 3.7);
            let curve = trace(side, |p| (p - center).length() <= radius);
            let lines = curve
                .segments
                .iter()
                .filter(|s| matches!(s, Segment::Line(_)));
            assert_eq!(lines.count(), 0, "raggio {radius}");
            assert!(
                curve.segments.len() <= 10,
                "raggio {radius}: {}",
                curve.segments.len()
            );
            let errors: Vec<f64> = flatten(&curve)
                .iter()
                .map(|p| ((*p - center).length() - radius).abs())
                .collect();
            let mean = errors.iter().sum::<f64>() / errors.len() as f64;
            assert!(mean < 0.2, "raggio {radius}: errore medio {mean}");
        }
    }

    #[test]
    fn rotated_squares_have_four_exact_corners() {
        for degrees in [0.0f64, 9.0, 20.0, 33.0, 45.0] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let center = point(30.2, 29.7);
            let half = 17.3;
            let curve = trace(60, |p| {
                let d = p - center;
                (d.x * cos + d.y * sin).abs() <= half && (d.y * cos - d.x * sin).abs() <= half
            });
            assert_eq!(curve.segments.len(), 4, "{degrees}°: {curve:?}");
            for s in &curve.segments {
                let distance = (s.end() - center).length();
                assert!(
                    (distance - half * 2f64.sqrt()).abs() < 0.8,
                    "{degrees}° {distance} {curve:?}"
                );
            }
        }
    }

    #[test]
    fn reversing_twice_is_the_identity() {
        let curve = trace(40, |p| {
            p.x + p.y * 0.3 < 25.0 && (p - point(5.0, 20.0)).length() < 18.0 && p.x > 2.0
        });
        assert_eq!(curve.reversed().reversed(), curve);
        assert_eq!(
            curve.reversed().start,
            curve.segments[curve.segments.len() - 1].end()
        );
    }
}
