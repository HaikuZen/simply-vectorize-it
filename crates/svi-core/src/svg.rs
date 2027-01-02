//! Scrittura dell'SVG.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::fmt::Write as _;

use crate::Options;
use crate::fit::{Curve, Point, Segment};
use crate::gradient::{Course, Gradient};
use crate::path::Pen;
use crate::radial::Oval;
use crate::regions::Regions;
use crate::topology::{OUTSIDE, Step, Topology};

/// Larghezza dei tratti sotto le giunture, se tutta l'immagine è opaca: copre i
/// pixel in cui i due bordi sfumano, anche in diagonale.
const SEAM: f64 = 1.75;

/// Colori delle regioni.
pub struct Paints<'a> {
    pub palette: &'a [[u8; 4]],
    /// Sfumatura di ogni regione, se non ha un colore solo.
    pub gradients: &'a [Option<Gradient>],
}

/// Riempimento di una forma o colore di un tratto. L'ordine è quello di disegno.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Paint {
    color: [u8; 4],
    /// Regione di cui usare la sfumatura; zero se il colore è uno solo.
    gradient: u32,
}

impl Paint {
    fn value(self) -> String {
        let [r, g, b, _] = self.color;
        match self.gradient {
            0 => hex([r, g, b]),
            region => format!("url(#g{region})"),
        }
    }

    fn fill(self) -> String {
        let mut out = format!("fill=\"{}\"", self.value());
        if self.color[3] < 255 {
            let _ = write!(
                out,
                " fill-opacity=\"{:.3}\"",
                f64::from(self.color[3]) / 255.0
            );
        }
        out
    }
}

/// Colori di una sfumatura da scrivere: gli altri si ricavano da quelli accanto,
/// con uno scarto di al più mezzo livello su 255: il solo arrotondamento.
fn needed(colors: &[[u8; 3]]) -> Vec<usize> {
    let between = |from: usize, to: usize| {
        (from + 1..to).all(|i| {
            let t = (i - from) as f64 / (to - from) as f64;
            (0..3).all(|k| {
                let [a, b, c] = [from, to, i].map(|i| f64::from(colors[i][k]));
                (a + (b - a) * t - c).abs() <= 0.5
            })
        })
    };
    let mut out = vec![0];
    let mut from = 0;
    while from + 1 < colors.len() {
        let after = from + 1..colors.len();
        from = after
            .rev()
            .find(|&to| between(from, to))
            .unwrap_or(from + 1);
        out.push(from);
    }
    out
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn write(
    regions: &Regions,
    paints: &Paints,
    topology: &Topology,
    curves: &[Curve],
    options: &Options,
    scale: usize,
) -> String {
    let layers = Layers::new(regions, paints, topology);
    // A dimensione doppia basta una cifra in meno.
    let digits = options.precision;
    let format = Format::new(if scale > 1 {
        digits.min(digits.max(2) - 1)
    } else {
        digits
    });
    // Ogni catena si arrotonda una volta sola: i due lati restano identici.
    let forward: Vec<Curve> = curves.iter().map(|c| format.round(c)).collect();
    let backward: Vec<Curve> = forward.iter().map(Curve::reversed).collect();

    let (w, h) = (regions.width, regions.height);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {w} {h}\">\n",
        w / scale,
        h / scale,
    );
    format.gradients(&mut out, paints.gradients);
    let mut seams = if options.seal_seams {
        layers.seams(&forward)
    } else {
        BTreeMap::new()
    };
    let width = if layers.solid() {
        format!(
            " stroke-width=\"{}\" stroke-linejoin=\"round\"",
            format.number(SEAM)
        )
    } else {
        String::new()
    };
    let same_style =
        |a: &Shape, b: &Shape| a.depth == b.depth && options.group_by_color && a.paint == b.paint;
    let shapes = layers.shapes();
    // Un confine scritto due volte deve avere la stessa forma in entrambe.
    let mut shared = vec![false; topology.chains.len()];
    let mut seen = shared.clone();
    for index in shapes.iter().flat_map(|s| &s.loops) {
        for step in &topology.loops[*index].steps {
            let chain = step.chain as usize;
            shared[chain] |= seen[chain];
            seen[chain] = true;
        }
    }
    let mut depth = None;
    for group in shapes.chunk_by(same_style) {
        if depth != Some(group[0].depth) {
            depth = Some(group[0].depth);
            let seams = seams.remove(&group[0].depth).unwrap_or_default();
            let sealed = !seams.is_empty();
            if sealed {
                let _ = writeln!(out, "<g fill=\"none\"{width}>");
            }
            for (paint, traces) in seams {
                // I due bordi sfumano in un pixel dello schermo a ogni
                // ingrandimento, quindi anche il tratto ha spessore fisso. Per
                // restare coperto deve seguire esattamente il confine.
                let _ = write!(
                    out,
                    "<path stroke=\"{}\" vector-effect=\"non-scaling-stroke\" d=\"",
                    paint.value()
                );
                let mut pen = Pen::new(&mut out, format.digits);
                for curve in &traces {
                    pen.start(format.units(curve.start));
                    format.segments(&mut pen, curve);
                }
                out.push_str("\"/>\n");
            }
            if sealed {
                out.push_str("</g>\n");
            }
        }
        let style = group[0].paint.fill();
        if group.len() > 1 {
            let _ = writeln!(out, "<g {style}>");
        }
        for shape in group {
            let native = match shape.loops[..] {
                [index] => match topology.loops[index].steps[..] {
                    [step] if !shared[step.chain as usize] => {
                        format.element(&forward[step.chain as usize])
                    }
                    _ => None,
                },
                _ => None,
            };
            let attributes = if group.len() == 1 {
                format!("{style} ")
            } else {
                String::new()
            };
            // La rotazione dell'elemento girerebbe anche la sua sfumatura.
            let native = native.filter(|(_, geometry)| {
                shape.paint.gradient == 0 || !geometry.contains("transform")
            });
            if let Some((name, geometry)) = native {
                let _ = writeln!(out, "<{name} {attributes}{geometry}/>");
                continue;
            }
            let _ = write!(out, "<path {attributes}");
            out.push_str("d=\"");
            let mut pen = Pen::new(&mut out, format.digits);
            for &index in &shape.loops {
                for (i, step) in topology.loops[index].steps.iter().enumerate() {
                    let source = if step.reversed { &backward } else { &forward };
                    let curve = &source[step.chain as usize];
                    if i == 0 {
                        pen.start(format.units(curve.start));
                    }
                    format.segments(&mut pen, curve);
                }
                pen.close();
            }
            out.push_str("\"/>\n");
        }
        if group.len() > 1 {
            out.push_str("</g>\n");
        }
    }
    out.push_str("</svg>\n");
    out
}

struct Shape {
    depth: u32,
    paint: Paint,
    loops: Vec<usize>,
}

/// Annidamento delle regioni e ordine di disegno: prima chi contiene, poi chi è
/// contenuto.
///
/// Se tutto ciò che sta in un foro è opaco, il foro si omette e il contenuto si
/// disegna sopra. Il confine è lo stesso, ma compare una volta sola e non
/// lascia trasparire lo sfondo tra due bordi sfumati.
struct Layers<'a> {
    regions: &'a Regions,
    paints: &'a Paints<'a>,
    topology: &'a Topology,
    /// Contorno esterno di ogni regione.
    outer: Vec<Option<usize>>,
    holes: Vec<Vec<usize>>,
    /// Regione attorno a ogni gruppo di catene.
    parent: Vec<u32>,
    /// Gruppi con soli contenuti opachi, a ogni livello.
    opaque: Vec<bool>,
    depth: Vec<u32>,
}

impl<'a> Layers<'a> {
    fn new(regions: &'a Regions, paints: &'a Paints<'a>, topology: &'a Topology) -> Self {
        let count = regions.colors.len();
        let mut layers = Self {
            regions,
            paints,
            topology,
            outer: vec![None; count],
            holes: vec![Vec::new(); count],
            parent: vec![OUTSIDE; topology.groups],
            opaque: vec![true; topology.groups],
            depth: vec![0; count],
        };
        let mut members = vec![Vec::new(); topology.groups];
        for (i, l) in topology.loops.iter().enumerate() {
            if l.outer {
                layers.outer[l.region as usize] = Some(i);
                members[l.group as usize].push(l.region);
            } else {
                layers.holes[l.region as usize].push(i);
                layers.parent[l.group as usize] = l.region;
            }
        }
        // Visita per livelli: i gruppi senza regione attorno, poi i loro fori.
        let mut order: Vec<u32> = Vec::with_capacity(count);
        for (group, members) in members.iter().enumerate() {
            if layers.parent[group] == OUTSIDE {
                order.extend(members);
            }
        }
        let mut next = 0;
        while next < order.len() {
            let region = order[next] as usize;
            next += 1;
            for &hole in &layers.holes[region] {
                for &inner in &members[topology.loops[hole].group as usize] {
                    layers.depth[inner as usize] = layers.depth[region] + 1;
                    order.push(inner);
                }
            }
        }
        for &region in order.iter().rev() {
            let solid = layers.color(region)[3] == 255
                && layers.holes[region as usize]
                    .iter()
                    .all(|&h| layers.opaque[topology.loops[h].group as usize]);
            if let (Some(i), false) = (layers.outer[region as usize], solid) {
                layers.opaque[topology.loops[i].group as usize] = false;
            }
        }
        layers
    }

    fn color(&self, region: u32) -> [u8; 4] {
        self.paints.palette[usize::from(self.regions.colors[region as usize])]
    }

    fn paint(&self, region: u32) -> Paint {
        let gradient = &self.paints.gradients[region as usize];
        Paint {
            color: self.color(region),
            gradient: gradient.as_ref().map_or(0, |_| region),
        }
    }

    /// Il foro che contiene il gruppo è coperto dalla regione attorno.
    fn covered(&self, group: usize) -> bool {
        let parent = self.parent[group];
        parent != OUTSIDE && self.opaque[group] && self.color(parent)[3] == 255
    }

    fn shapes(&self) -> Vec<Shape> {
        let mut order: Vec<u32> = (1..self.regions.colors.len() as u32)
            .filter(|&r| self.color(r)[3] > 0)
            .collect();
        order.sort_by_key(|&r| {
            let area = self.regions.areas[r as usize];
            let depth = self.depth[r as usize];
            (depth, self.color(r), std::cmp::Reverse(area), r)
        });
        order
            .into_iter()
            .map(|r| {
                let holes = self.holes[r as usize].iter().copied();
                let kept = holes.filter(|&h| !self.covered(self.topology.loops[h].group as usize));
                Shape {
                    depth: self.depth[r as usize],
                    paint: self.paint(r),
                    loops: self.outer[r as usize].into_iter().chain(kept).collect(),
                }
            })
            .collect()
    }

    /// Tutte le regioni sono opache: insieme coprono l'intera immagine.
    fn solid(&self) -> bool {
        (1..self.regions.colors.len() as u32).all(|r| self.color(r)[3] == 255)
    }

    /// Tratti lungo i confini tra regioni opache affiancate, per livello e
    /// colore. Vanno tracciati sotto entrambe: i due bordi sfumati si mescolano
    /// così tra loro e non con lo sfondo.
    ///
    /// Se tutto è opaco le forme coprono comunque i tratti, che possono essere
    /// più larghi e unire confini consecutivi.
    fn seams(&self, curves: &[Curve]) -> Seams {
        let depths = self.seam_depths();
        let loose = self.solid();
        let owners = if loose {
            self.few_owners(&depths)
        } else {
            let chains = self.topology.chains.iter();
            chains
                .map(|c| [c.left, c.right].map(|r| (self.regions.areas[r as usize], r)))
                .map(|[a, b]| a.max(b).1)
                .collect()
        };
        let mut out = Seams::new();
        for l in &self.topology.loops {
            // Livello del tratto che questa regione deve tracciare, se c'è.
            let own = |step: &Step| {
                let chain = step.chain as usize;
                depths[chain].filter(|_| owners[chain] == l.region)
            };
            // Si parte da un'interruzione, se c'è, per non spezzare un tratto.
            let first = l.steps.iter().position(|s| own(s).is_none()).unwrap_or(0);
            let mut steps = l.steps.clone();
            steps.rotate_left(first);
            for run in steps.chunk_by(|a, b| loose && own(a) == own(b)) {
                let Some(depth) = own(&run[0]) else {
                    continue;
                };
                let mut parts = run.iter().map(|step| {
                    let curve = &curves[step.chain as usize];
                    if loose && step.reversed {
                        curve.reversed()
                    } else {
                        curve.clone()
                    }
                });
                let Some(mut trace) = parts.next() else {
                    continue;
                };
                trace.segments.extend(parts.flat_map(|c| c.segments));
                let traces = out.entry(depth).or_default();
                traces.entry(self.paint(l.region)).or_default().push(trace);
            }
        }
        out
    }

    /// Livello a cui tracciare la giuntura di ogni catena, se ne ha una.
    fn seam_depths(&self) -> Vec<Option<u32>> {
        let mut group_of = vec![0; self.topology.chains.len()];
        for l in &self.topology.loops {
            for step in &l.steps {
                group_of[step.chain as usize] = l.group as usize;
            }
        }
        let chains = self.topology.chains.iter().zip(group_of);
        chains
            .map(|(chain, group)| {
                let sides = [chain.left, chain.right];
                let solid = |r: u32| r != OUTSIDE && self.color(r)[3] == 255;
                let layered = self.covered(group) && sides.contains(&self.parent[group]);
                let [a, b] = sides.map(|r| self.depth[r as usize]);
                (!layered && sides.into_iter().all(solid)).then_some(a.min(b))
            })
            .collect()
    }

    /// Assegna ogni giuntura a una delle due regioni, cominciando da quella che
    /// ne ha di più: poche regioni con lunghi tratti continui.
    fn few_owners(&self, depths: &[Option<u32>]) -> Vec<u32> {
        let chains = &self.topology.chains;
        let mut of: Vec<Vec<u32>> = vec![Vec::new(); self.regions.colors.len()];
        for (i, chain) in chains.iter().enumerate() {
            if depths[i].is_some() {
                of[chain.left as usize].push(i as u32);
                of[chain.right as usize].push(i as u32);
            }
        }
        let mut left: Vec<usize> = of.iter().map(Vec::len).collect();
        // A parità conta l'estensione, così il colore del tratto è quello che
        // si nota di meno.
        let key = |count: usize, r: u32| (count, self.regions.areas[r as usize], Reverse(r));
        let mut queue: BinaryHeap<_> = (0..of.len() as u32)
            .map(|r| key(left[r as usize], r))
            .collect();
        let mut owners = vec![OUTSIDE; chains.len()];
        while let Some((count, _, Reverse(region))) = queue.pop() {
            let now = left[region as usize];
            if count != now {
                queue.push(key(now, region));
                continue;
            }
            if now == 0 {
                break;
            }
            for &i in &of[region as usize] {
                let (i, chain) = (i as usize, &chains[i as usize]);
                if owners[i] == OUTSIDE {
                    owners[i] = region;
                    left[chain.left as usize] -= 1;
                    left[chain.right as usize] -= 1;
                }
            }
        }
        owners
    }
}

/// Tratti sotto le giunture, per livello e colore.
type Seams = BTreeMap<u32, BTreeMap<Paint, Vec<Curve>>>;

struct Format {
    digits: usize,
    scale: f64,
}

impl Format {
    fn new(precision: u8) -> Self {
        Self {
            digits: usize::from(precision),
            scale: 10f64.powi(i32::from(precision)),
        }
    }

    /// Coordinate dell'immagine, non della forma: così un tratto e la forma che lo
    /// copre hanno la stessa sfumatura.
    /// Cerchio dell'ultimo colore; un ovale è un cerchio ruotato e schiacciato.
    fn circle(&self, oval: &Oval, far: f64) -> String {
        let [x, y] = oval.center.map(|v| self.number(v));
        let ([long, short], angle) = oval.axes();
        let r = self.number(long * far);
        if oval.bend == [0.0; 2] {
            return format!("cx=\"{x}\" cy=\"{y}\" r=\"{r}\"");
        }
        let (angle, ratio) = (self.number(angle), (short / long * 1e4).round() / 1e4);
        format!(
            "cx=\"0\" cy=\"0\" r=\"{r}\" gradientTransform=\"translate({x} {y})rotate({angle})scale(1 {ratio})\""
        )
    }

    fn gradients(&self, out: &mut String, gradients: &[Option<Gradient>]) {
        if gradients.iter().all(Option::is_none) {
            return;
        }
        out.push_str("<defs>\n");
        for (region, gradient) in gradients.iter().enumerate() {
            let Some(Gradient { course, colors }) = gradient else {
                continue;
            };
            let last = colors.len() - 1;
            let mut stops = String::new();
            for i in needed(colors) {
                let offset = match course.offset(i as f64 / last as f64) {
                    0.0 => String::new(),
                    at => format!(" offset=\"{}\"", (at * 1000.0).round() / 1000.0),
                };
                let _ = write!(stops, "<stop{offset} stop-color=\"{}\"/>", hex(colors[i]));
            }
            let (name, place) = match course {
                Course::Linear([a, b]) => {
                    let [x1, y1, x2, y2] = [a.x, a.y, b.x, b.y].map(|v| self.number(v));
                    let place = format!("x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\"");
                    ("linear", place)
                }
                Course::Radial(oval, [_, far]) => ("radial", self.circle(oval, *far)),
            };
            let _ = writeln!(
                out,
                "<{name}Gradient id=\"g{region}\" gradientUnits=\"userSpaceOnUse\" {place}>{stops}</{name}Gradient>"
            );
        }
        out.push_str("</defs>\n");
    }

    fn round(&self, curve: &Curve) -> Curve {
        let r = |p: Point| Point {
            x: (p.x * self.scale).round() / self.scale,
            y: (p.y * self.scale).round() / self.scale,
        };
        Curve {
            start: r(curve.start),
            segments: curve
                .segments
                .iter()
                .map(|s| match *s {
                    Segment::Line(p) => Segment::Line(r(p)),
                    Segment::Cubic(a, b, p) => Segment::Cubic(r(a), r(b), r(p)),
                    Segment::Arc {
                        radii,
                        angle,
                        clockwise,
                        end,
                    } => Segment::Arc {
                        radii: r(radii),
                        angle,
                        clockwise,
                        end: r(end),
                    },
                })
                .collect(),
        }
    }

    /// Coordinate in unità dell'ultima cifra.
    fn units(&self, p: Point) -> [i64; 2] {
        [p.x, p.y].map(|v| (v * self.scale).round() as i64)
    }

    fn segments(&self, pen: &mut Pen, curve: &Curve) {
        for segment in &curve.segments {
            match *segment {
                Segment::Line(p) => pen.line(self.units(p)),
                Segment::Cubic(a, b, p) => pen.cubic([a, b, p].map(|p| self.units(p))),
                Segment::Arc {
                    radii,
                    angle,
                    clockwise,
                    end,
                } => {
                    let sweep = f64::from(u8::from(clockwise));
                    let shape = [radii.x, radii.y, angle, 0.0, sweep].map(|v| self.number(v));
                    pen.arc(&shape, self.units(end));
                }
            }
        }
    }

    /// Elemento SVG equivalente a una curva chiusa, con i suoi attributi.
    fn element(&self, curve: &Curve) -> Option<(&'static str, String)> {
        let mut xs = vec![curve.start.x];
        let mut ys = vec![curve.start.y];
        let mut lines = 0;
        let mut arcs = 0;
        let mut turned = 0.0;
        let mut radii = Point::default();
        let mut from = curve.start;
        for segment in &curve.segments {
            let to = segment.end();
            match *segment {
                Segment::Line(_) if from.x == to.x || from.y == to.y => lines += 1,
                Segment::Arc {
                    radii: r, angle, ..
                } => {
                    arcs += 1;
                    radii = r;
                    turned = angle;
                }
                _ => return None,
            }
            xs.push(to.x);
            ys.push(to.y);
            from = to;
        }
        let range = |values: &[f64]| {
            let low = values.iter().copied().fold(f64::INFINITY, f64::min);
            let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (low, high)
        };
        let ((left, right), (top, bottom)) = (range(&xs), range(&ys));
        let mut out = String::new();
        let mut attribute = |name: &str, value: f64| {
            if !out.is_empty() {
                out.push(' ');
            }
            let _ = write!(out, "{name}=\"{}\"", self.number(value));
        };
        match (lines, arcs) {
            (0, 4) => {
                // I quattro punti sono opposti a due a due rispetto al centro.
                let opposite = curve.segments[1].end();
                let center = (curve.start + opposite) * 0.5;
                attribute("cx", center.x);
                attribute("cy", center.y);
                if radii.x == radii.y {
                    attribute("r", radii.x);
                    return Some(("circle", out));
                }
                attribute("rx", radii.x);
                attribute("ry", radii.y);
                if turned != 0.0 {
                    let _ = write!(
                        out,
                        " transform=\"rotate({} {} {})\"",
                        self.number(turned),
                        self.number(center.x),
                        self.number(center.y)
                    );
                }
                Some(("ellipse", out))
            }
            (4, 0 | 4) if curve.segments.len() == 4 + arcs => {
                attribute("x", left);
                attribute("y", top);
                attribute("width", right - left);
                attribute("height", bottom - top);
                if arcs > 0 {
                    attribute("rx", radii.x);
                }
                Some(("rect", out))
            }
            _ => None,
        }
    }

    fn number(&self, value: f64) -> String {
        let mut text = format!("{value:.*}", self.digits);
        if text.contains('.') {
            text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
        }
        if text == "-0" {
            text = "0".to_owned();
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_on_the_way_are_not_written() {
        let gray = |v: u8| [v; 3];
        assert_eq!(needed(&[10, 20, 31, 41].map(gray)), [0, 3]);
        assert_eq!(needed(&[10, 20, 40, 60, 60].map(gray)), [0, 1, 3, 4]);
        assert_eq!(needed(&[10, 90].map(gray)), [0, 1]);
    }
}
