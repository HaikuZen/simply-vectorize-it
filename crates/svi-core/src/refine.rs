//! Verifica delle forme piccole sui pixel.
//!
//! In una lettera alta pochi pixel i campioni del bordo non bastano a
//! distinguere uno spigolo da una curva: accanto al vertice la copertura mescola
//! due lati. L'area coperta di ogni pixel invece li distingue bene. Qui si
//! propone per ogni contorno una versione a spigoli vivi, se ne spostano i
//! vertici finché la copertura calcolata coincide con quella osservata, e si
//! sostituiscono le parti in cui spiega l'immagine meglio della curva.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::edge::Edges;
use crate::fit::{Curve, Line, Point, Samples, Segment, bezier, fit_line, intersect, level, point};
use crate::primitive::flatten;
use crate::topology::{Chain, OUTSIDE, Topology, Vertex};

/// Lato massimo, in pixel, e campioni massimi di una forma da verificare.
const MAX_SIDE: usize = 96;
/// Parti in cui si divide un arco.
const ARC_PARTS: u32 = 8;
const MAX_SAMPLES: usize = 260;
/// Coordinate che si possono cercare insieme: il costo cresce col cubo.
const MAX_KNOBS: usize = 160;
/// Costo di un lato e di una curva. Una curva ha più libertà di un lato e spiega
/// anche ciò che non c'è: deve meritarsela.
const LINE_COST: f64 = 1.5;
const CUBIC_COST: f64 = 2.5;
/// Pesi dello scarto quadratico della copertura e dei campioni, in unità di
/// rumore.
const PIXEL_WEIGHT: f64 = 0.3;
const SAMPLE_WEIGHT: f64 = 0.6;
/// Peggioramento ammesso per rendere un lato orizzontale o verticale.
const SNAP: f64 = 0.5;

/// Contorno di una regione.
struct Part {
    contour: usize,
    /// Positivo se la regione sta a sinistra.
    sign: f64,
    /// Regione dall'altra parte.
    beyond: u32,
}

/// Copertura osservata di una regione nel rettangolo che la contiene.
struct Window {
    x: f64,
    y: f64,
    width: usize,
    height: usize,
    /// Con il peso da dare allo scarto.
    cover: Vec<(f64, f64)>,
}

/// Contorno chiuso dell'immagine di partenza.
struct Contour<'a> {
    chain: &'a Chain,
    /// Posizione tra le catene da disegnare, se una modifica non l'ha tolto.
    place: Option<usize>,
    samples: Option<Samples>,
    curve: Curve,
}

/// Rifinisce le curve delle forme piccole. I contorni da considerare sono quelli
/// di `original`, che con le modifiche ai colori possono essere più di quelli
/// da disegnare: `fit` adatta i mancanti, così una modifica non sposta gli altri.
pub fn refine(
    topology: &Topology,
    original: &Topology,
    edges: &Edges,
    samples: Vec<Option<Samples>>,
    curves: &mut [Curve],
    fit: impl Fn(&Chain) -> (Option<Samples>, Curve),
) {
    let closed = |c: &&Chain| c.ends.is_none() && c.left != OUTSIDE && c.right != OUTSIDE;
    // L'inizio di una catena chiusa e il suo verso dipendono solo dal disegno.
    let mut ready: BTreeMap<[Vertex; 2], (usize, Option<Samples>)> = topology
        .chains
        .iter()
        .zip(samples)
        .enumerate()
        .filter(|(_, (chain, _))| closed(chain))
        .map(|(i, (chain, samples))| ([chain.points[0], chain.points[1]], (i, samples)))
        .collect();
    let mut contours: Vec<Contour> = original
        .chains
        .iter()
        .filter(closed)
        .map(|chain| {
            let found = ready
                .remove(&[chain.points[0], chain.points[1]])
                .filter(|(i, _)| topology.chains[*i].points == chain.points);
            let place = found.as_ref().map(|f| f.0);
            let (samples, curve) = match found {
                Some((i, samples)) => (samples, curves[i].clone()),
                None => fit(chain),
            };
            Contour {
                chain,
                place,
                samples,
                curve,
            }
        })
        .collect();

    // Contorni di ogni regione, e se la regione sta a sinistra.
    let mut shapes: BTreeMap<u32, Vec<Part>> = BTreeMap::new();
    for (contour, Contour { chain, .. }) in contours.iter().enumerate() {
        for (region, left, beyond) in [
            (chain.left, true, chain.right),
            (chain.right, false, chain.left),
        ] {
            shapes.entry(region).or_default().push(Part {
                contour,
                sign: if left { 1.0 } else { -1.0 },
                beyond,
            });
        }
    }
    let mut order: Vec<u32> = shapes.keys().copied().collect();
    order.sort_by_key(|&r| (Reverse(edges.area(r)), r));
    let mut done = vec![false; contours.len()];
    for region in order {
        let parts = &shapes[&region];
        if parts.iter().any(|p| done[p.contour]) {
            continue;
        }
        let Some(window) = observe(&contours, edges, region, parts) else {
            continue;
        };
        for part in parts {
            done[part.contour] = true;
            let Some(samples) = contours[part.contour]
                .samples
                .as_ref()
                .filter(|s| s.skip > 0)
            else {
                continue;
            };
            let mut rest = vec![0.0; window.cover.len()];
            for other in parts.iter().filter(|p| p.contour != part.contour) {
                window.add(&mut rest, &contours[other.contour].curve, other.sign);
            }
            let curve = &contours[part.contour].curve;
            if let Some(better) = improve(&window, &rest, part.sign, samples, curve) {
                contours[part.contour].curve = better;
            }
        }
    }
    for contour in contours {
        if let Some(place) = contour.place {
            curves[place] = contour.curve;
        }
    }
}

/// Copertura di una regione piccola, circondata da un solo colore.
fn observe(contours: &[Contour], edges: &Edges, region: u32, parts: &[Part]) -> Option<Window> {
    let (mut low, mut high) = ((u32::MAX, u32::MAX), (0, 0));
    let mut area = 0i64;
    for part in parts {
        for p in contours[part.contour].chain.points.windows(2) {
            let ((ax, ay), (bx, by)) = (p[0], p[1]);
            low = (low.0.min(ax), low.1.min(ay));
            high = (high.0.max(ax), high.1.max(ay));
            let k = i64::from(ax) * i64::from(by) - i64::from(bx) * i64::from(ay);
            area += if part.sign > 0.0 { k } else { -k };
        }
    }
    let (w, h) = ((high.0 - low.0) as usize, (high.1 - low.1) as usize);
    // Con tutti i confini noti l'area racchiusa è quella della regione.
    if w > MAX_SIDE || h > MAX_SIDE || area.unsigned_abs() != 2 * u64::from(edges.area(region)) {
        return None;
    }
    let around = parts[0].beyond;
    if parts
        .iter()
        .any(|p| edges.color(p.beyond) != edges.color(around))
    {
        return None;
    }
    let (x, y) = (i64::from(low.0) - 2, i64::from(low.1) - 2);
    let (width, height) = (w + 4, h + 4);
    let cover = (0..width * height)
        .map(|i| {
            let (x, y) = (x + (i % width) as i64, y + (i / width) as i64);
            edges.share(x, y, region, around, |label| {
                parts.iter().any(|p| p.beyond == label)
            })
        })
        .collect();
    Some(Window {
        x: x as f64,
        y: y as f64,
        width,
        height,
        cover,
    })
}

impl Window {
    /// Aggiunge l'area a destra di un lato, con segno: le differenze lungo ogni
    /// riga si sommano poi da sinistra.
    fn line(&self, out: &mut [f64], a: Point, b: Point, sign: f64) {
        let (w, h) = (self.width as f64, self.height as f64);
        let place = |p: Point| point(p.x - self.x, (p.y - self.y).clamp(0.0, h));
        let (a, b) = (place(a), place(b));
        let (top, bottom, sign) = if a.y < b.y {
            (a, b, sign)
        } else {
            (b, a, -sign)
        };
        if bottom.y - top.y < 1e-12 {
            return;
        }
        let slope = (bottom.x - top.x) / (bottom.y - top.y);
        let at = |y: f64| (top.x + (y - top.y) * slope).clamp(0.0, w - 1e-9);
        let mut row = top.y.floor() as usize;
        while row < self.height && (row as f64) < bottom.y {
            let (y0, y1) = (top.y.max(row as f64), bottom.y.min(row as f64 + 1.0));
            let (xa, xb) = (at(y0), at(y1));
            let (x0, x1) = (xa.min(xb), xa.max(xb));
            let total = (y1 - y0) * sign;
            let (first, last) = (x0 as usize, x1 as usize);
            for cell in first..=last {
                let (from, to) = (x0.max(cell as f64), x1.min(cell as f64 + 1.0));
                let part = if last == first {
                    total
                } else {
                    total * (to - from) / (x1 - x0)
                };
                let middle = (from + to) / 2.0 - cell as f64;
                let i = row * self.width + cell;
                out[i] += part * (1.0 - middle);
                if cell + 1 < self.width {
                    out[i + 1] += part * middle;
                }
            }
            row += 1;
        }
    }

    fn segment(&self, out: &mut [f64], from: Point, segment: &Segment, sign: f64) {
        let mut from = from;
        let to = segment.end();
        match *segment {
            Segment::Line(_) => self.line(out, from, to, sign),
            Segment::Cubic(a, b, _) => {
                let ends = [from, a, b, to];
                for i in 1..=12 {
                    let next = bezier(ends, f64::from(i) / 12.0).0;
                    self.line(out, from, next, sign);
                    from = next;
                }
            }
            Segment::Arc {
                radii,
                angle,
                clockwise,
                ..
            } => {
                for next in flatten(from, radii, angle, clockwise, to, ARC_PARTS) {
                    self.line(out, from, next, sign);
                    from = next;
                }
            }
        }
    }

    fn add(&self, out: &mut [f64], curve: &Curve, sign: f64) {
        let mut from = curve.start;
        for segment in &curve.segments {
            self.segment(out, from, segment, sign);
            from = segment.end();
        }
    }

    /// Differenza tra copertura calcolata e osservata.
    fn gaps(&self, differences: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; differences.len()];
        for (row, (differences, cover)) in differences
            .chunks(self.width)
            .zip(self.cover.chunks(self.width))
            .enumerate()
        {
            let mut sum = 0.0;
            for (i, (d, cover)) in differences.iter().zip(cover).enumerate() {
                sum += d;
                out[row * self.width + i] = (sum - cover.0) * cover.1;
            }
        }
        out
    }

    fn error(&self, rest: &[f64], curve: &Curve, sign: f64) -> f64 {
        let mut all = rest.to_vec();
        self.add(&mut all, curve, sign);
        self.gaps(&all).iter().map(|g| g * g).sum()
    }
}

fn improve(
    window: &Window,
    rest: &[f64],
    sign: f64,
    samples: &Samples,
    curve: &Curve,
) -> Option<Curve> {
    if samples.points.len() > MAX_SAMPLES
        || samples.points.len() < 6
        || curve
            .segments
            .iter()
            .any(|s| matches!(s, Segment::Arc { .. }))
    {
        return None;
    }
    let weight = PIXEL_WEIGHT / samples.noise.powi(2);
    let cost = |curve: &Curve| {
        let nodes: f64 = curve
            .segments
            .iter()
            .map(|s| {
                if matches!(s, Segment::Line(_)) {
                    LINE_COST
                } else {
                    CUBIC_COST
                }
            })
            .sum();
        nodes + weight * window.error(rest, curve, sign)
    };
    let mut best = (cost(curve), None);
    let pull = samples.noise.powi(2);
    let polish = |base: &Curve, best: &mut (f64, Option<Curve>)| {
        let mut polished = settle(window, rest, sign, pull, base);
        straighten(&mut polished, &cost);
        let total = cost(&polished);
        if total < best.0 {
            *best = (total, Some(polished));
        }
    };
    polish(curve, &mut best);
    let curve = &best.1.clone().unwrap_or_else(|| curve.clone());
    if let Some(corners) = polygon(samples) {
        let sharp = Curve {
            start: corners[0],
            segments: corners[1..]
                .iter()
                .chain(&corners[..1])
                .map(|&p| Segment::Line(p))
                .collect(),
        };
        let mut sharp = settle(window, rest, sign, pull, &sharp);
        straighten(&mut sharp, &cost);
        let whole = cost(&sharp);
        if whole < best.0 {
            best = (whole, Some(sharp.clone()));
        }
        if let Some((total, mixed)) = splice(curve, &sharp, &cost)
            && total < best.0
        {
            best = (total, Some(mixed));
        }
    }
    let base = best.1.clone().unwrap_or_else(|| curve.clone());
    polish(&base, &mut best);
    best.1
}

/// Sceglie per ogni tratto tra due rette comuni la versione meno costosa.
fn splice(curve: &Curve, sharp: &Curve, cost: &dyn Fn(&Curve) -> f64) -> Option<(f64, Curve)> {
    let sides = |c: &Curve| {
        let mut from = c.start;
        c.segments
            .iter()
            .map(|s| {
                let a = from;
                from = s.end();
                (a, from, matches!(s, Segment::Line(_)))
            })
            .collect::<Vec<_>>()
    };
    let (own, other) = (sides(curve), sides(sharp));
    // Coppie di lati, uno per versione, che giacciono sulla stessa retta.
    let mut anchors: Vec<(usize, usize)> = Vec::new();
    for (i, &(a, b, line)) in own.iter().enumerate() {
        let Some(along) = (b - a).unit().filter(|_| line) else {
            continue;
        };
        let length = (b - a).length();
        let found = other
            .iter()
            .enumerate()
            .filter_map(|(j, &(p, q, _))| {
                let (s, t) = ((p - a).dot(along), (q - a).dot(along));
                let (low, high) = (s.max(0.0), t.min(length));
                let near = |p: Point| (p - a).cross(along).abs() < 0.4;
                let direction = (q - p).unit()?;
                let at = |k: f64| p + direction * ((k - s) / direction.dot(along).max(0.1));
                (high - low > 1.0 && near(at(low)) && near(at(high))).then_some((high - low, j))
            })
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, j)) = found {
            anchors.push((i, j));
        }
    }
    // L'ordine deve essere lo stesso nelle due versioni.
    let n = other.len();
    let first = anchors.first()?.1;
    let mut last = 0;
    anchors.retain(|&(_, j)| {
        let j = (j + n - first) % n;
        let keep = j >= last;
        last = last.max(j);
        keep
    });
    if anchors.len() < 2 {
        return None;
    }
    let arcs = anchors.len();
    let build = |choice: &[bool]| {
        let mut segments: Vec<Segment> = Vec::new();
        let mut start = None;
        for k in 0..arcs {
            let (a, b) = (anchors[k], anchors[(k + 1) % arcs]);
            let (source, from, to) = if choice[k] {
                (sharp, a.1, b.1)
            } else {
                (curve, a.0, b.0)
            };
            let m = source.segments.len();
            // Dalla fine del primo lato comune all'inizio del secondo.
            let count = (to + m - from - 1) % m;
            let corner = source.segments[from].end();
            if start.is_none() {
                start = Some(corner);
            } else {
                segments.push(Segment::Line(corner));
            }
            segments.extend((1..=count).map(|i| source.segments[(from + i) % m]));
        }
        let start = start.unwrap_or_default();
        segments.push(Segment::Line(start));
        Curve { start, segments }
    };
    let mut choice = vec![false; arcs];
    let mut best = cost(&build(&choice));
    for _ in 0..2 {
        for k in 0..arcs {
            choice[k] = !choice[k];
            let now = cost(&build(&choice));
            if now < best {
                best = now;
            } else {
                choice[k] = !choice[k];
            }
        }
    }
    choice.iter().any(|&c| c).then(|| (best, build(&choice)))
}

/// Poligono che descrive i campioni con pochi lati, anche se alcuni sono lunghi
/// due o tre pixel.
fn polygon(samples: &Samples) -> Option<Vec<Point>> {
    let n = samples.points.len();
    let first = sides(samples, 0);
    let middle = first[first.len() / 2] % n;
    let cuts = sides(samples, middle);
    if cuts.len() < 4 {
        return None;
    }
    let lines: Vec<Line> = cuts
        .windows(2)
        .map(|c| side(samples, c[0], c[1]).0)
        .collect();
    let count = lines.len();
    Some(
        (0..count)
            .map(|i| {
                let (a, b) = (&lines[(i + count - 1) % count], &lines[i]);
                let at = cuts[i] as isize;
                let middle = (samples.at(at - 1) + samples.at(at)) * 0.5;
                intersect(a, b)
                    .filter(|p| (*p - middle).length() < 2.5)
                    .unwrap_or(middle)
            })
            .collect(),
    )
}

/// Retta di un lato e suo costo.
fn side(samples: &Samples, from: usize, to: usize) -> (Line, f64) {
    let (from, to) = (from as isize, to as isize);
    let count = to - from;
    let skip = match count {
        ..=2 => 0,
        3..=7 => 1,
        _ => 2,
    };
    let core = samples.range(from + skip, to - skip);
    let first = samples.upright(from);
    let axis = (from..to).all(|i| samples.upright(i) == first);
    let flat = || {
        let (mut sum, mut n) = (Point::default(), 0.0);
        for p in core.clone() {
            sum = sum + p;
            n += 1.0;
        }
        let travel = samples.at(to - 1) - samples.at(from);
        let direction = if first {
            point(0.0, if travel.y < 0.0 { -1.0 } else { 1.0 })
        } else {
            point(if travel.x < 0.0 { -1.0 } else { 1.0 }, 0.0)
        };
        let origin = sum * (1.0 / n);
        let error = core
            .clone()
            .map(|p| (p - origin).cross(direction).powi(2))
            .sum();
        Line {
            origin,
            direction,
            error,
        }
    };
    let line = if axis && count <= 5 {
        flat()
    } else if count < 6 {
        let all = samples.range(from, to);
        fit_line(all).unwrap_or_else(flat)
    } else {
        let line = fit_line(core.clone()).unwrap_or_else(flat);
        level(&line, core.clone(), samples.noise).unwrap_or(line)
    };
    let few = match count {
        1 => 1.5,
        2 => 0.5,
        _ => 0.0,
    };
    // Su un lato obliquo anche gli estremi devono restare vicini.
    let ends: f64 = if axis || count < 6 {
        0.0
    } else {
        (from..from + skip)
            .chain(to - skip..to)
            .map(|i| (samples.at(i) - line.origin).cross(line.direction).powi(2))
            .sum()
    };
    let error = (line.error + ends) / samples.noise.powi(2);
    (line, LINE_COST + few + SAMPLE_WEIGHT * error)
}

/// Estremi dei lati del poligono di costo minimo, a partire da un campione.
fn sides(samples: &Samples, start: usize) -> Vec<usize> {
    let n = samples.points.len();
    let mut best = vec![(f64::INFINITY, 0usize); n + 1];
    best[0].0 = 0.0;
    for i in 0..n {
        let mut failures = 0;
        for j in i + 1..=n {
            let (_, cost) = side(samples, start + i, start + j);
            if cost > LINE_COST * 5.0 {
                failures += 1;
                if failures > 3 {
                    break;
                }
                continue;
            }
            failures = 0;
            if best[i].0 + cost < best[j].0 {
                best[j] = (best[i].0 + cost, i);
            }
        }
    }
    let mut out = vec![start + n];
    let mut at = n;
    while at > 0 {
        at = best[at].1;
        out.push(start + at);
    }
    out.reverse();
    out
}

/// Grandezza che la rifinitura può cambiare. I nodi portano con sé le maniglie.
#[derive(Clone, Copy)]
enum Knob {
    /// Fine di un segmento, lungo x o y.
    Node(usize, Point),
    /// Maniglia di una curva, la seconda se `true`, lungo una direzione.
    Handle(usize, bool, Point),
    /// Rotazione della tangente nel nodo in fondo a un segmento.
    Turn(usize),
}

/// Contorno chiuso come lati indipendenti, con la natura di ogni nodo.
#[derive(Clone)]
struct Outline {
    segments: Vec<Segment>,
    /// Il nodo in fondo al segmento è liscio.
    smooth: Vec<bool>,
}

impl Outline {
    fn new(curve: &Curve) -> Self {
        let mut out = Self {
            segments: curve.segments.clone(),
            smooth: Vec::new(),
        };
        let count = out.segments.len();
        out.smooth = (0..count)
            .map(|i| {
                let next = (i + 1) % count;
                let curved = [i, next]
                    .iter()
                    .any(|&k| matches!(out.segments[k], Segment::Cubic(..)));
                let (a, b) = (out.arrival(i).unit(), out.departure(next).unit());
                curved && a.zip(b).is_some_and(|(a, b)| a.dot(b) > 0.998)
            })
            .collect();
        out
    }

    fn start(&self, i: usize) -> Point {
        let count = self.segments.len();
        self.segments[(i + count - 1) % count].end()
    }

    fn arrival(&self, i: usize) -> Point {
        match self.segments[i] {
            Segment::Cubic(_, b, end) => end - b,
            ref s => s.end() - self.start(i),
        }
    }

    fn departure(&self, i: usize) -> Point {
        match self.segments[i] {
            Segment::Cubic(a, ..) => a - self.start(i),
            ref s => s.end() - self.start(i),
        }
    }

    fn knobs(&self) -> Vec<Knob> {
        let count = self.segments.len();
        let mut out = Vec::new();
        for i in 0..count {
            let axes = [point(1.0, 0.0), point(0.0, 1.0)];
            out.extend(axes.map(|a| Knob::Node(i, a)));
            let next = (i + 1) % count;
            let both = matches!(self.segments[i], Segment::Cubic(..))
                && matches!(self.segments[next], Segment::Cubic(..));
            if self.smooth[i] && both {
                out.push(Knob::Turn(i));
            }
            if matches!(self.segments[i], Segment::Cubic(..)) {
                let before = (i + count - 1) % count;
                for (second, smooth, along) in [
                    (false, self.smooth[before], self.departure(i)),
                    (true, self.smooth[i], self.arrival(i) * -1.0),
                ] {
                    match along.unit().filter(|_| smooth) {
                        Some(along) => out.push(Knob::Handle(i, second, along)),
                        None => out.extend(axes.map(|a| Knob::Handle(i, second, a))),
                    }
                }
            }
        }
        out
    }

    fn apply(&mut self, knob: Knob, by: f64) {
        let count = self.segments.len();
        match knob {
            Knob::Node(i, axis) => {
                let by = axis * by;
                match &mut self.segments[i] {
                    Segment::Line(p) => *p = *p + by,
                    Segment::Cubic(_, b, p) => (*b, *p) = (*b + by, *p + by),
                    Segment::Arc { .. } => {}
                }
                if let Segment::Cubic(a, ..) = &mut self.segments[(i + 1) % count] {
                    *a = *a + by;
                }
            }
            Knob::Handle(i, second, along) => {
                if let Segment::Cubic(a, b, _) = &mut self.segments[i] {
                    let handle = if second { b } else { a };
                    *handle = *handle + along * by;
                }
            }
            Knob::Turn(i) => {
                let node = self.segments[i].end();
                let reach = self
                    .arrival(i)
                    .length()
                    .max(self.departure((i + 1) % count).length());
                let (sin, cos) = (by / reach.max(0.5)).sin_cos();
                let turn = |p: &mut Point| {
                    let d = *p - node;
                    *p = node + point(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
                };
                if let Segment::Cubic(_, b, _) = &mut self.segments[i] {
                    turn(b);
                }
                if let Segment::Cubic(a, ..) = &mut self.segments[(i + 1) % count] {
                    turn(a);
                }
            }
        }
    }

    /// Accanto a una retta la maniglia di un nodo liscio ne segue la direzione.
    fn align(&mut self) {
        let count = self.segments.len();
        for i in (0..count).filter(|&i| self.smooth[i]) {
            let (next, node) = ((i + 1) % count, self.segments[i].end());
            let (before, after) = (self.arrival(i), self.departure(next));
            match (self.segments[i], self.segments[next]) {
                (Segment::Line(_), Segment::Cubic(_, b, end)) => {
                    if let Some(along) = before.unit() {
                        let a = node + along * after.length();
                        self.segments[next] = Segment::Cubic(a, b, end);
                    }
                }
                (Segment::Cubic(a, _, end), Segment::Line(_)) => {
                    if let Some(along) = after.unit() {
                        let b = node - along * before.length();
                        self.segments[i] = Segment::Cubic(a, b, end);
                    }
                }
                _ => {}
            }
        }
    }

    fn touched(&self, knob: Knob) -> [usize; 2] {
        match knob {
            Knob::Node(i, _) | Knob::Turn(i) => [i, (i + 1) % self.segments.len()],
            Knob::Handle(i, ..) => [i, i],
        }
    }

    fn draw(&self, window: &Window, out: &mut [f64], which: [usize; 2], sign: f64) {
        for (k, &i) in which.iter().enumerate() {
            if k == 0 || which[0] != which[1] {
                window.segment(out, self.start(i), &self.segments[i], sign);
            }
        }
    }

    fn curve(&self) -> Curve {
        Curve {
            start: self.start(0),
            segments: self.segments.clone(),
        }
    }
}

/// Muove nodi e maniglie finché la copertura coincide con quella osservata:
/// minimi quadrati con un'attrazione debole verso la posizione di partenza.
fn settle(window: &Window, rest: &[f64], sign: f64, pull: f64, curve: &Curve) -> Curve {
    const STEP: f64 = 0.02;
    let mut outline = Outline::new(curve);
    let gaps_of = |outline: &Outline| {
        let mut out = rest.to_vec();
        for i in 0..outline.segments.len() {
            outline.draw(window, &mut out, [i, i], sign);
        }
        window.gaps(&out)
    };
    let squares = |gaps: &[f64]| gaps.iter().map(|g| g * g).sum::<f64>();
    let mut gaps = gaps_of(&outline);
    let mut now = squares(&gaps);
    for _ in 0..6 {
        let knobs = outline.knobs();
        let size = knobs.len();
        if size > MAX_KNOBS {
            break;
        }
        let mut columns: Vec<Vec<(usize, f64)>> = Vec::with_capacity(size);
        for &knob in &knobs {
            let mut change = vec![0.0; rest.len()];
            let which = outline.touched(knob);
            outline.draw(window, &mut change, which, -sign);
            let mut moved = outline.clone();
            moved.apply(knob, STEP);
            moved.draw(window, &mut change, which, sign);
            let mut column = Vec::new();
            for (row, cells) in change.chunks(window.width).enumerate() {
                let mut sum = 0.0;
                for (k, d) in cells.iter().enumerate() {
                    sum += d;
                    let i = row * window.width + k;
                    if sum.abs() > 1e-9 {
                        column.push((i, sum / STEP * window.cover[i].1));
                    }
                }
            }
            columns.push(column);
        }
        let mut matrix = vec![vec![0.0; size + 1]; size];
        let mut dense = vec![0.0; rest.len()];
        for i in 0..size {
            columns[i].iter().for_each(|&(k, v)| dense[k] = v);
            for j in i..size {
                let dot: f64 = columns[j].iter().map(|&(k, v)| v * dense[k]).sum();
                matrix[i][j] = dot;
                matrix[j][i] = dot;
            }
            matrix[i][i] += pull;
            matrix[i][size] = -columns[i].iter().map(|&(k, v)| v * gaps[k]).sum::<f64>();
            columns[i].iter().for_each(|&(k, _)| dense[k] = 0.0);
        }
        let shift = solve(matrix);
        let mut scale = 1.0;
        let mut moved = false;
        for _ in 0..4 {
            let mut next = outline.clone();
            for (&knob, by) in knobs.iter().zip(&shift) {
                next.apply(knob, (by * scale).clamp(-1.0, 1.0));
            }
            next.align();
            let g = gaps_of(&next);
            let s = squares(&g);
            if s < now {
                moved = now - s > 0.01 * now;
                (outline, gaps, now) = (next, g, s);
                break;
            }
            scale *= 0.4;
        }
        if !moved {
            break;
        }
    }
    outline.curve()
}

/// Toglie i vertici superflui tra due rette e rende orizzontali o verticali i
/// lati che quasi lo sono, se i pixel non dicono il contrario.
fn straighten(curve: &mut Curve, cost: &dyn Fn(&Curve) -> f64) {
    let mut now = cost(curve);
    let mut i = 0;
    while i < curve.segments.len() && curve.segments.len() > 3 {
        let count = curve.segments.len();
        let line = |k: usize| matches!(curve.segments[k % count], Segment::Line(_));
        if line(i) && line(i + 1) {
            let mut fewer = curve.clone();
            fewer.segments.remove(i);
            fewer.start = fewer.segments[count - 2].end();
            let next = cost(&fewer);
            if next < now {
                (*curve, now) = (fewer, next);
                continue;
            }
        }
        i += 1;
    }
    let count = curve.segments.len();
    for i in 0..count {
        let j = (i + count - 1) % count;
        let Segment::Line(b) = curve.segments[i] else {
            continue;
        };
        let a = curve.segments[j].end();
        let d = b - a;
        let middle = (a + b) * 0.5;
        let (to_a, to_b) = if d.x.abs() < 0.12 * d.y.abs() && d.x.abs() < 0.5 {
            (point(middle.x, a.y), point(middle.x, b.y))
        } else if d.y.abs() < 0.12 * d.x.abs() && d.y.abs() < 0.5 {
            (point(a.x, middle.y), point(b.x, middle.y))
        } else {
            continue;
        };
        if a == to_a {
            continue;
        }
        let mut next = Outline::new(curve);
        for (k, by) in [(j, to_a - a), (i, to_b - b)] {
            next.apply(Knob::Node(k, by), 1.0);
        }
        next.align();
        let next = next.curve();
        let e = cost(&next);
        if e < now + SNAP {
            (*curve, now) = (next, e);
        }
    }
}

/// Eliminazione di Gauss su una matrice simmetrica definita positiva.
fn solve(mut m: Vec<Vec<f64>>) -> Vec<f64> {
    let n = m.len();
    for c in 0..n {
        let top = m[c].clone();
        for row in m.iter_mut().skip(c + 1) {
            let k = row[c] / top[c];
            if k != 0.0 {
                row[c..]
                    .iter_mut()
                    .zip(&top[c..])
                    .for_each(|(v, t)| *v -= k * t);
            }
        }
    }
    let mut out = vec![0.0; n];
    for i in (0..n).rev() {
        let rest: f64 = (i + 1..n).map(|j| m[i][j] * out[j]).sum();
        out[i] = (m[i][n] - rest) / m[i][i];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::absolute;
    use crate::{Edits, Limits, Options, RgbaImage, Segmentation};

    /// Rettangoli di un grigio dato, uno sull'altro, con i bordi sfumati.
    fn picture(size: u32, shapes: &[([f64; 4], f64)]) -> RgbaImage {
        let inside = |from: f64, to: f64, k: u32| {
            (to.min(f64::from(k) + 1.0) - from.max(f64::from(k))).max(0.0)
        };
        let pixels = (0..size * size)
            .flat_map(|i| {
                let (x, y) = (i % size, i / size);
                let v = shapes.iter().fold(255.0, |v, ([x0, y0, x1, y1], gray)| {
                    v + (gray - v) * inside(*x0, *x1, x) * inside(*y0, *y1, y)
                });
                let v = v.round() as u8;
                [v, v, v, 255]
            })
            .collect();
        RgbaImage::new(size, size, pixels, &Limits::default()).unwrap()
    }

    /// Tracciati chiusi di un colore.
    fn outlines<'a>(svg: &'a str, color: &str) -> Vec<&'a str> {
        let start = format!("<path fill=\"{color}\" d=\"");
        svg.lines()
            .filter_map(|line| line.strip_prefix(&start))
            .collect()
    }

    fn window(width: usize, height: usize) -> Window {
        Window {
            x: 0.0,
            y: 0.0,
            width,
            height,
            cover: vec![(0.0, 1.0); width * height],
        }
    }

    #[test]
    fn coverage_is_the_area_inside() {
        let window = window(6, 5);
        let corners = [
            point(1.25, 0.5),
            point(4.5, 1.5),
            point(3.75, 4.25),
            point(0.5, 3.0),
        ];
        let mut out = vec![0.0; 30];
        let mut area = 0.0;
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            window.line(&mut out, a, b, 1.0);
            area += a.cross(b) / 2.0;
        }
        let cover = window.gaps(&out);
        assert!((cover.iter().sum::<f64>().abs() - area.abs()).abs() < 1e-9);
        // Il pixel (2, 2) è tutto dentro, (5, 0) tutto fuori.
        assert!((cover[14].abs() - 1.0).abs() < 1e-9 && cover[5].abs() < 1e-9);
    }

    #[test]
    fn small_letters_keep_their_corners() {
        // Una T con l'asta larga meno di tre pixel.
        let image = picture(
            24,
            &[([4.3, 4.6, 14.2, 7.0], 0.0), ([7.9, 7.0, 10.6, 18.4], 0.0)],
        );
        let svg = absolute(&crate::vectorize(&image, &Options::default()).unwrap());
        let letter = outlines(&svg, "#000000")[0];
        assert!(!letter.contains('C'), "{svg}");
        assert_eq!(letter.matches('L').count(), 8, "{svg}");
    }

    #[test]
    fn edits_do_not_move_small_outlines() {
        // Una lettera con un occhio, che poi prende il colore della lettera.
        let image = picture(
            32,
            &[
                ([6.4, 5.3, 15.7, 20.6], 0.0),
                ([9.6, 8.2, 12.5, 11.8], 255.0),
                ([15.7, 16.4, 19.8, 20.6], 0.0),
            ],
        );
        let options = Options::default();
        let parts = Segmentation::new(&image, &options).unwrap();
        let plain = absolute(&parts.draw(&Edits::default(), &options).unwrap().svg);
        let (letter, eye) = (parts.labels()[12 * 32 + 7], parts.labels()[10 * 32 + 11]);
        assert_ne!(letter, eye);
        let edits = Edits {
            regions: vec![(eye, parts.colors()[letter as usize])],
            ..Edits::default()
        };
        let filled = absolute(&parts.draw(&edits, &options).unwrap().svg);
        let outer = |svg: &str| {
            let path = outlines(svg, "#000000")[0];
            path[..path.find('Z').unwrap()].to_owned()
        };
        assert_eq!(outer(&plain), outer(&filled));
        assert!(!outer(&plain).contains('C'), "{plain}");
        assert!(
            plain.matches("<rect").count() > filled.matches("<rect").count(),
            "{plain}{filled}"
        );
    }
}
