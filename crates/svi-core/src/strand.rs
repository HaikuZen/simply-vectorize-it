//! Contorni che proseguono oltre un nodo.
//!
//! Una fascia di sfumatura che finisce contro una lettera ne divide il contorno
//! in due catene. Il nodo però non appartiene alla forma: adattare le catene una
//! per volta lascerebbe lì punte e tagli. Dove un confine debole incontra due
//! confini forti, questi si adattano come un solo filo, che si divide dopo; il
//! confine debole finisce sul filo già disegnato.

use crate::edge::{Edges, Trace};
use crate::fit::{Curve, Meeting, Point, Segment, bezier, fit_line, point};
use crate::topology::{Chain, OUTSIDE, Step, Topology, Vertex};

/// Contrasto massimo del confine debole rispetto al meno forte degli altri due.
const WEAK: f32 = 0.5;
/// Sotto questo rapporto il confine debole quasi non si vede, e la forma attorno
/// al nodo non conta.
const FAINT: f32 = 0.2;
/// Punti provati su una curva per trovare quello più vicino a un nodo.
const PROBES: usize = 24;
/// Lunghezza minima di una curva rispetto ai lati del reticolo che segue, e
/// margine in pixel.
const SHORTEST: f64 = 0.5;
const SLACK: f64 = 2.0;
/// Lati del reticolo da cui si ricava la direzione del contorno in un nodo.
const AHEAD: usize = 3;
/// Distanza oltre la quale un nodo non si allontana volentieri dal reticolo.
const ASTRAY: f64 = 1.5;

/// Una o più catene da adattare insieme.
pub struct Strand {
    pub chain: Chain,
    steps: Vec<Step>,
    /// Nodi attraversati, con la posizione nei punti della catena. In un filo
    /// chiuso l'ultimo passo finisce nell'ultimo nodo, e il primo comincia lì.
    passed: Vec<(usize, u32)>,
}

impl Strand {
    /// L'unica catena del filo, se non attraversa nodi.
    pub fn single(&self) -> Option<usize> {
        self.passed.is_empty().then(|| self.steps[0].chain as usize)
    }
}

/// Fili di tutto il disegno, in un ordine in cui ognuno finisce su nodi fissi o
/// su fili precedenti.
pub fn strands(topology: &Topology, edges: &Edges) -> Vec<Strand> {
    let count = topology.nodes.len();
    let (mut through, gaps) = if edges.noisy() {
        passages(topology, edges)
    } else {
        // Nelle immagini pulite i nodi si collocano già bene dai campioni.
        (vec![None; count], vec![0.0; count])
    };
    let mut round = 0;
    let (strands, order) = loop {
        let strands = link(topology, &through);
        let (order, tangled) = sort(&strands, count);
        if tangled.is_empty() {
            break (strands, order);
        }
        // Fili che finiscono l'uno sull'altro: ognuno rinuncia al passaggio meno
        // dritto, e se non basta a tutti.
        round += 1;
        for i in tangled {
            let nodes = strands[i].passed.iter().map(|p| p.1 as usize);
            if round > ROUNDS {
                nodes.for_each(|n| through[n] = None);
            } else if let Some(worst) = nodes.max_by(|&a, &b| gaps[a].total_cmp(&gaps[b])) {
                through[worst] = None;
            }
        }
    };
    let mut strands: Vec<Option<Strand>> = strands.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|i| strands[i].take())
        .collect()
}

/// Tentativi di sciogliere i fili che dipendono l'uno dall'altro.
const ROUNDS: usize = 8;

/// Campioni usati per la retta di un tratto, e quelli che devono starci oltre il
/// nodo. I più vicini al nodo sono confusi dal terzo colore.
const LINE: std::ops::RangeInclusive<usize> = 4..=10;
const BEYOND: usize = 3;
const CONFUSED: usize = 1;
/// Scarto dei campioni dalla propria retta e da quella del tratto che prosegue,
/// in pixel.
const STRAIGHT: f64 = 0.2;
const ALIGNED: f64 = 0.9;

/// Quanto un tratto prosegue nell'altro: scarto dell'uno dalla retta
/// dell'altro. I campioni si allontanano dal nodo.
fn departure(a: &[Point], b: &[Point]) -> f64 {
    let past = |line: &[Point], other: &[Point]| {
        let line = line.get(CONFUSED..).unwrap_or_default();
        let fit = LINE
            .rev()
            .filter(|&m| m <= line.len())
            .filter_map(|m| Some((m, fit_line(line[..m].iter().copied())?)))
            .find(|(m, fit)| fit.error <= STRAIGHT * STRAIGHT * *m as f64);
        let other: Vec<Point> = other.iter().copied().skip(CONFUSED).take(BEYOND).collect();
        let (Some((m, fit)), true) = (fit, other.len() > 1) else {
            return f64::INFINITY;
        };
        // Dall'altra parte del nodo, non di nuovo lungo lo stesso tratto.
        let ahead = line[m - 1] - line[0];
        if (other[other.len() - 1] - other[0]).dot(ahead) >= 0.0 {
            return f64::INFINITY;
        }
        let gap = |p: &Point| (*p - fit.origin).cross(fit.direction).powi(2);
        (other.iter().map(gap).sum::<f64>() / other.len() as f64).sqrt()
    };
    past(a, b).min(past(b, a))
}

/// Estremo di una catena: indice, e se è quello iniziale.
type End = (u32, bool);

/// Per ogni nodo, i due estremi che proseguono l'uno nell'altro, e di quanto si
/// scostano da una retta comune.
fn passages(topology: &Topology, edges: &Edges) -> (Vec<Option<[End; 2]>>, Vec<f64>) {
    let mut ends: Vec<Vec<(End, f32)>> = vec![Vec::new(); topology.nodes.len()];
    for (i, chain) in topology.chains.iter().enumerate() {
        let Some([from, to]) = chain.ends else {
            continue;
        };
        let p = &chain.points;
        let border = chain.left == OUTSIDE || chain.right == OUTSIDE;
        for (node, start, side) in [(from, true, &p[..2]), (to, false, &p[p.len() - 2..])] {
            // Il bordo dell'immagine non si adatta ai campioni.
            let contrast = if border {
                f32::NAN
            } else {
                edges.contrast(side)
            };
            ends[node as usize].push(((i as u32, start), contrast));
        }
    }
    let mut traced: Vec<Option<Trace>> = topology.chains.iter().map(|_| None).collect();
    let pass = |mut ends: Vec<(End, f32)>| {
        ends.sort_by(|a, b| a.1.total_cmp(&b.1));
        let [weak, a, b] = ends[..] else {
            return (None, 0.0);
        };
        if !b.1.is_finite() {
            return (None, 0.0);
        }
        if weak.1 < FAINT * a.1 {
            return (Some([a.0, b.0]), 0.0);
        }
        // Una forma davanti alle altre due ne interrompe il confine, e il suo
        // contorno prosegue dritto.
        let samples = [weak, a, b].map(|((i, start), _)| {
            let trace =
                traced[i as usize].get_or_insert_with(|| edges.trace(&topology.chains[i as usize]));
            let near = LINE.end() + CONFUSED;
            let n = trace.points.len();
            let at = |i: usize| if start { i } else { n - 1 - i };
            let near = (0..n.min(near)).map(at);
            // Un tratto a gradini non dice dove va, a meno che non segua i pixel.
            if trace.smooth
                || near
                    .clone()
                    .all(|i| trace.upright[i] == trace.upright[at(0)])
            {
                near.map(|i| trace.points[i]).collect()
            } else {
                Vec::new()
            }
        });
        let pair = [(0, 1), (0, 2), (1, 2)]
            .map(|(p, q)| (departure(&samples[p], &samples[q]), [ends[p].0, ends[q].0]))
            .into_iter()
            .min_by(|p, q| p.0.total_cmp(&q.0))
            .filter(|(gap, _)| *gap <= ALIGNED);
        // Il contrasto da solo può ingannare: una lettera bianca su un cielo chiaro
        // vi si distingue meno della propria ombra.
        match pair {
            Some((gap, pair)) => (Some(pair), gap),
            None => ((weak.1 < WEAK * a.1).then_some([a.0, b.0]), ALIGNED),
        }
    };
    ends.into_iter().map(pass).unzip()
}

fn link(topology: &Topology, through: &[Option<[End; 2]>]) -> Vec<Strand> {
    let chains = &topology.chains;
    // Passo successivo oltre la fine di `step`, e nodo attraversato.
    let next = |step: Step| -> Option<(Step, u32)> {
        let start = step.reversed;
        let node = chains[step.chain as usize].ends?[usize::from(!start)];
        let [a, b] = through[node as usize]?;
        let here = (step.chain, start);
        let other = if a == here {
            b
        } else if b == here {
            a
        } else {
            return None;
        };
        let step = Step {
            chain: other.0,
            reversed: !other.1,
        };
        Some((step, node))
    };
    let flip = |s: Step| Step {
        chain: s.chain,
        reversed: !s.reversed,
    };
    let mut done = vec![false; chains.len()];
    let mut strands = Vec::new();
    for i in 0..chains.len() {
        if done[i] {
            continue;
        }
        let own = Step {
            chain: i as u32,
            reversed: false,
        };
        // Fino all'inizio del filo, o di nuovo qui se è chiuso.
        let (mut first, mut closed) = (own, false);
        while let Some((step, _)) = next(flip(first)) {
            if step == flip(own) {
                closed = true;
                break;
            }
            first = flip(step);
        }
        if closed {
            first = own;
        }
        let (mut steps, mut nodes) = (vec![first], Vec::new());
        while let Some((step, node)) = next(steps[steps.len() - 1]) {
            nodes.push(node);
            if step == first {
                break;
            }
            steps.push(step);
        }
        steps.iter().for_each(|s| done[s.chain as usize] = true);
        strands.push(join(chains, steps, nodes, closed));
    }
    strands
}

fn join(chains: &[Chain], steps: Vec<Step>, nodes: Vec<u32>, closed: bool) -> Strand {
    let side = |s: Step, left: bool| {
        let chain = &chains[s.chain as usize];
        if left == s.reversed {
            chain.right
        } else {
            chain.left
        }
    };
    let (first, last) = (steps[0], steps[steps.len() - 1]);
    let mut points: Vec<Vertex> = Vec::new();
    let mut at = Vec::new();
    for step in &steps {
        points.pop();
        let p = chains[step.chain as usize].points.iter();
        if step.reversed {
            points.extend(p.rev());
        } else {
            points.extend(p);
        }
        at.push(points.len() - 1);
    }
    let end = |s: Step, start: bool| {
        chains[s.chain as usize]
            .ends
            .map(|e| e[usize::from(start == s.reversed)])
    };
    let mut strand = Strand {
        chain: Chain {
            points,
            left: side(first, true),
            right: side(first, false),
            ends: None,
        },
        passed: at.into_iter().zip(nodes).collect(),
        steps,
    };
    if closed {
        strand.normalize();
    } else {
        strand.chain.ends = end(first, true).zip(end(last, false)).map(|(a, b)| [a, b]);
    }
    strand
}

impl Strand {
    /// Un filo chiuso comincia come una catena chiusa di `topology`: dal
    /// vertice più in alto a sinistra, verso destra. Così il risultato è lo
    /// stesso se una modifica toglie i nodi.
    fn normalize(&mut self) {
        let points = &mut self.chain.points;
        points.pop();
        let n = points.len();
        let start = (0..n)
            .min_by_key(|&i| (points[i].1, points[i].0))
            .unwrap_or(0);
        points.rotate_left(start);
        for (at, _) in &mut self.passed {
            *at = (*at + n - start) % n;
        }
        if points[1].1 != points[0].1 {
            points[1..].reverse();
            self.passed
                .iter_mut()
                .for_each(|(at, _)| *at = (n - *at) % n);
            std::mem::swap(&mut self.chain.left, &mut self.chain.right);
            // Il passo k va dal nodo k − 1 al nodo k: rovesciando, il primo
            // passo deve finire nel primo nodo.
            self.passed.reverse();
            self.steps.iter_mut().for_each(|s| s.reversed = !s.reversed);
            self.steps.reverse();
            self.steps.rotate_right(1);
        }
        points.push(points[0]);
    }

    /// Divide la curva del filo tra le sue catene, e fissa i nodi attraversati.
    /// Il confine che finisce sul filo lo incontra dove `meets` è più piccolo.
    pub fn split(
        &self,
        curve: &Curve,
        meets: &[Meeting],
        nodes: &mut [Point],
        curves: &mut [Option<Curve>],
    ) {
        let path = Path::new(curve);
        let closed = self.chain.ends.is_none();
        let turn = path.segments.len() as f64;
        let mut cuts: Vec<f64> = Vec::new();
        let round = self.chain.points.len() - 1;
        for (k, &(at, node)) in self.passed.iter().enumerate() {
            let (last, end) = match (cuts.first(), cuts.last()) {
                (Some(&first), Some(&last)) if closed => (last, first + turn),
                (_, Some(&last)) => (last, turn),
                _ => (0.0, turn),
            };
            // Tra due nodi la curva non è più lunga dei lati del reticolo, né
            // molto più corta: così due nodi vicini non si scambiano.
            let steps = match k.checked_sub(1).map(|k| self.passed[k].0) {
                Some(before) => Some((at + round - before) % round),
                None => (!closed).then_some(at),
            };
            let (from, to) = steps.map_or((last, end), |steps| {
                let near = |length: f64| path.ahead(last, length).min(end);
                let steps = steps as f64;
                (near(steps * SHORTEST - SLACK), near(steps + SLACK))
            });
            let cut = path.nearest(
                (&self.chain.points, at),
                closed,
                &meets[node as usize],
                from,
                to,
            );
            cuts.push(cut);
            nodes[node as usize] = path.at(cut).0;
        }
        let place = |i: usize| nodes[self.passed[i].1 as usize];
        let count = self.passed.len();
        for (k, step) in self.steps.iter().enumerate() {
            let (from, start) = if k > 0 {
                (cuts[k - 1], place(k - 1))
            } else if closed {
                (cuts[count - 1] - turn, place(count - 1))
            } else {
                (0.0, curve.start)
            };
            let (to, end) = if k < count {
                (cuts[k], place(k))
            } else {
                (turn, path.at(turn).0)
            };
            let piece = path.piece(from, to, start, end);
            curves[step.chain as usize] = Some(if step.reversed {
                piece.reversed()
            } else {
                piece
            });
        }
    }
}

/// Ordina i fili: uno che finisce su un altro viene dopo. Se alcuni dipendono
/// l'uno dall'altro li restituisce a parte, con quelli che li collegano.
fn sort(strands: &[Strand], nodes: usize) -> (Vec<usize>, Vec<usize>) {
    let mut owner = vec![None; nodes];
    for (i, strand) in strands.iter().enumerate() {
        for &(_, node) in &strand.passed {
            owner[node as usize] = Some(i);
        }
    }
    let mut before = vec![Vec::new(); strands.len()];
    let mut after = vec![Vec::new(); strands.len()];
    for (i, strand) in strands.iter().enumerate() {
        for &end in strand.chain.ends.iter().flatten() {
            if let Some(owner) = owner[end as usize] {
                before[i].push(owner);
                after[owner].push(i);
            }
        }
    }
    let order = peel(&before, &after);
    let mut tangled = vec![true; strands.len()];
    if order.len() < strands.len() {
        // Chi aspetta un intreccio senza farne parte si toglie dal fondo.
        let ends = peel(&after, &before);
        order.iter().chain(&ends).for_each(|&i| tangled[i] = false);
    } else {
        tangled.fill(false);
    }
    let tangled = (0..strands.len()).filter(|&i| tangled[i]).collect();
    (order, tangled)
}

/// Elementi che si possono mettere in fila dopo tutti i loro `before`.
fn peel(before: &[Vec<usize>], after: &[Vec<usize>]) -> Vec<usize> {
    let mut waiting: Vec<usize> = before.iter().map(Vec::len).collect();
    let mut order: Vec<usize> = (0..before.len()).filter(|&i| waiting[i] == 0).collect();
    let mut read = 0;
    while let Some(&i) = order.get(read) {
        read += 1;
        for &j in &after[i] {
            waiting[j] -= 1;
            if waiting[j] == 0 {
                order.push(j);
            }
        }
    }
    order
}

/// Curva percorsa da un parametro: la parte intera è il segmento.
struct Path {
    /// Estremi e maniglie; un lato ha le maniglie a un terzo.
    segments: Vec<([Point; 4], bool)>,
    /// Lunghezza dall'inizio, a intervalli regolari del parametro.
    lengths: Vec<f64>,
}

/// Corde con cui si misura la lunghezza di un segmento.
const CHORDS: usize = 16;

impl Path {
    fn new(curve: &Curve) -> Self {
        let mut from = curve.start;
        let segments = curve
            .segments
            .iter()
            .map(|segment| {
                let end = segment.end();
                let part = match *segment {
                    Segment::Cubic(a, b, _) => ([from, a, b, end], false),
                    _ => {
                        let third = (end - from) * (1.0 / 3.0);
                        ([from, from + third, end - third, end], true)
                    }
                };
                from = end;
                part
            })
            .collect();
        let mut path = Self {
            segments,
            lengths: vec![0.0],
        };
        for i in 0..path.segments.len() * CHORDS {
            let point = |i: usize| {
                let (ends, _) = path.segments[(i / CHORDS).min(path.segments.len() - 1)];
                bezier(ends, (i % CHORDS) as f64 / CHORDS as f64).0
            };
            let to = if (i + 1) % CHORDS == 0 {
                path.segments[i / CHORDS].0[3]
            } else {
                point(i + 1)
            };
            path.lengths
                .push(path.lengths[i] + (to - point(i)).length());
        }
        path
    }

    /// Parametro raggiunto percorrendo `length` pixel da `from`, al più un giro.
    fn ahead(&self, from: f64, length: f64) -> f64 {
        let turn = self.segments.len() as f64;
        let all = self.lengths[self.lengths.len() - 1];
        if length <= 0.0 {
            return from;
        }
        if length >= all {
            return from + turn;
        }
        let round = (from / turn).floor();
        let start = (from - round * turn) * CHORDS as f64;
        let i = start as usize;
        let chord = |i: usize| self.lengths[i + 1] - self.lengths[i];
        let mut goal = self.lengths[i] + chord(i) * (start - i as f64) + length;
        let mut extra = 0.0;
        if goal >= all {
            goal -= all;
            extra = turn;
        }
        let j = self.lengths.partition_point(|&l| l <= goal) - 1;
        let j = j.min(self.lengths.len() - 2);
        let part = (goal - self.lengths[j]) / chord(j).max(1e-12);
        let u = (j as f64 + part.min(1.0)) / CHORDS as f64;
        (u + extra + round * turn).max(from)
    }

    fn locate(&self, u: f64) -> (usize, f64) {
        let n = self.segments.len();
        let i = u.floor();
        ((i as i64).rem_euclid(n as i64) as usize, u - i)
    }

    /// Posizione e direzione.
    fn at(&self, u: f64) -> (Point, Point) {
        let (i, t) = if u == self.segments.len() as f64 {
            // La fine di una curva aperta non è il suo inizio.
            (self.segments.len() - 1, 1.0)
        } else {
            self.locate(u)
        };
        let (ends, _) = self.segments[i];
        let (p, tangent, _) = bezier(ends, t);
        (p, tangent)
    }

    /// Parametro tra `from` e `to` del punto dove arriva il confine che finisce
    /// in un vertice del contorno, e dove la curva va nello stesso verso: in un
    /// tratto sottile l'altro lato può essere più vicino.
    fn nearest(
        &self,
        (points, at): (&[Vertex], usize),
        closed: bool,
        meeting: &Meeting,
        from: f64,
        to: f64,
    ) -> f64 {
        let n = points.len() - 1;
        let vertex = |i: usize| {
            let (x, y) = points[i];
            point(f64::from(x), f64::from(y))
        };
        let (before, after) = if closed {
            ((at + n - AHEAD.min(n)) % n, (at + AHEAD) % n)
        } else {
            (at.saturating_sub(AHEAD), (at + AHEAD).min(n))
        };
        let (target, heading) = (vertex(at), vertex(after) - vertex(before));
        let distance = |u: f64| {
            let (p, tangent) = self.at(u);
            let gap = p - target;
            let wrong = if tangent.dot(heading) < 0.0 { 1e6 } else { 0.0 };
            let far = (gap.length() - ASTRAY).max(0.0);
            meeting.distance(gap) + far * far + wrong
        };
        let count = ((to - from).ceil() as usize).max(1) * PROBES;
        let step = (to - from) / count as f64;
        let probe = |i: usize| from + step * i as f64;
        let best = (0..=count)
            .map(|i| (distance(probe(i)), i))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0, |b| b.1);
        let (mut low, mut high) = (probe(best.saturating_sub(1)), probe((best + 1).min(count)));
        for _ in 0..30 {
            let third = (high - low) / 3.0;
            if distance(low + third) <= distance(high - third) {
                high -= third;
            } else {
                low += third;
            }
        }
        ((low + high) / 2.0).clamp(from, to)
    }

    fn piece(&self, from: f64, to: f64, start: Point, end: Point) -> Curve {
        let mut segments = Vec::new();
        let mut u = from;
        while to - u > 1e-9 {
            let stop = (u.floor() + 1.0).min(to);
            let (i, t) = self.locate(u);
            let (ends, straight) = self.segments[i];
            let s = t + (stop - u);
            if stop - u > 1e-9 {
                // Maniglie della parte tra `t` e `s`, dalle derivate agli estremi.
                let ((a, da, _), (b, db, _)) = (bezier(ends, t), bezier(ends, s));
                let b = if stop < to { b } else { end };
                segments.push(if straight {
                    Segment::Line(b)
                } else {
                    let third = (s - t) / 3.0;
                    Segment::Cubic(a + da * third, b - db * third, b)
                });
            }
            u = stop;
        }
        match segments.last_mut() {
            // L'ultimo segmento può essere stato saltato perché nullo.
            Some(Segment::Line(p) | Segment::Cubic(_, _, p)) => *p = end,
            _ => segments.push(Segment::Line(end)),
        }
        Curve { start, segments }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixture::blend;
    use crate::palette::Indexed;
    use crate::{fit, regions, topology};

    const SIDE: usize = 48;

    /// Un cerchio scuro sfumato davanti a due fasce di colore simile.
    fn curves() -> (topology::Topology, Vec<Curve>, usize) {
        let palette = [
            [200, 180, 170, 255],
            [215, 190, 170, 255],
            [20, 20, 60, 255],
        ];
        drawn(palette, |x, y| 14.5 - (x - 24.3).hypot(y - 23.6))
    }

    /// Due fasce, e davanti una forma con la copertura data in ogni pixel.
    fn drawn(
        palette: [[u8; 4]; 3],
        cover: impl Fn(f64, f64) -> f64,
    ) -> (topology::Topology, Vec<Curve>, usize) {
        let band = |i: usize| usize::from(i / SIDE >= 22);
        let cover = |i: usize| {
            let (x, y) = ((i % SIDE) as f64 + 0.5, (i / SIDE) as f64 + 0.5);
            cover(x, y).clamp(0.0, 1.0)
        };
        let count = SIDE * SIDE;
        let mut indexed = Indexed {
            palette: palette.to_vec(),
            pixels: (0..count)
                .map(|i| if cover(i) > 0.5 { 2 } else { band(i) as u16 })
                .collect(),
        };
        let pixels: Vec<_> = (0..count)
            .map(|i| {
                let (under, t) = (palette[band(i)], cover(i));
                blend([0, 1, 2, 3].map(|k| {
                    (f64::from(under[k]) * (1.0 - t) + f64::from(palette[2][k]) * t).round() as u8
                }))
            })
            .collect();
        let regions = regions::segment(&mut indexed, SIDE, SIDE, 0);
        let topology = topology::build(&regions);
        let edges = Edges::new(&pixels, &palette, &regions, 0.01);
        let passed = strands(&topology, &edges)
            .iter()
            .map(|s| s.passed.len())
            .sum();
        let curves = fit::fit_all(&topology, &topology, &edges, SIDE as u32, SIDE as u32, 0.6);
        (topology, curves, passed)
    }

    #[test]
    fn faint_bands_do_not_dent_the_outline() {
        let (topology, curves, passed) = curves();
        assert_eq!(passed, 2);
        let mut seen = 0;
        for (chain, curve) in topology.chains.iter().zip(&curves) {
            let inner = |(x, y): Vertex| (1..47).contains(&x) && (1..47).contains(&y);
            // Il confine tra le due fasce è una riga orizzontale.
            let level = chain.points.iter().all(|p| p.1 == chain.points[0].1);
            if level || !chain.points.iter().all(|&p| inner(p)) {
                continue;
            }
            seen += 1;
            let path = Path::new(curve);
            for i in 0..=curve.segments.len() * 8 {
                let (p, _) = path.at(i as f64 / 8.0);
                let radius = (p.x - 24.3).hypot(p.y - 23.6);
                assert!((radius - 14.0).abs() < 0.25, "{p:?} {radius}");
            }
        }
        assert_eq!(seen, 2);
    }

    #[test]
    fn a_shape_in_front_stays_straight() {
        // Una lettera chiara davanti al cielo e alla propria ombra: si distingue
        // dal cielo meno di quanto il cielo si distingua dall'ombra.
        let palette = [
            [147, 184, 203, 255],
            [38, 61, 84, 255],
            [247, 243, 231, 255],
        ];
        let edge = |y: f64| 20.3 + 0.15 * y;
        let (topology, curves, passed) = drawn(palette, |x, y| edge(y) - x + 0.5);
        assert_eq!(passed, 1);
        let node = topology
            .nodes
            .iter()
            .position(|n| n.1 == 22 && n.0 > 0 && n.0 < 48);
        let node = node.unwrap() as u32;
        let mut seen = 0;
        for (chain, curve) in topology.chains.iter().zip(&curves) {
            let level = chain.points.iter().all(|p| p.1 == chain.points[0].1);
            if level || !chain.ends.is_some_and(|e| e.contains(&node)) {
                continue;
            }
            seen += 1;
            let path = Path::new(curve);
            for i in 0..=curve.segments.len() * 8 {
                let (p, _) = path.at(i as f64 / 8.0);
                assert!((p.x - edge(p.y)).abs() < 0.3, "{p:?}");
            }
        }
        assert_eq!(seen, 2);
    }

    #[test]
    fn chains_still_meet_at_the_nodes() {
        let (topology, curves, _) = curves();
        for outline in topology.loops.iter().filter(|l| l.steps.len() > 1) {
            let directed: Vec<Curve> = outline
                .steps
                .iter()
                .map(|s| {
                    let curve = &curves[s.chain as usize];
                    if s.reversed {
                        curve.reversed()
                    } else {
                        curve.clone()
                    }
                })
                .collect();
            for (i, curve) in directed.iter().enumerate() {
                let end = curve.segments[curve.segments.len() - 1].end();
                assert_eq!(end, directed[(i + 1) % directed.len()].start);
            }
        }
    }

    #[test]
    fn lengths_follow_the_curve() {
        let square = Curve {
            start: point(0.0, 0.0),
            segments: [(10.0, 0.0), (10.0, 10.0), (0.0, 10.0), (0.0, 0.0)]
                .map(|(x, y)| Segment::Line(point(x, y)))
                .to_vec(),
        };
        let path = Path::new(&square);
        assert!((path.ahead(0.5, 10.0) - 1.5).abs() < 1e-9);
        assert!((path.ahead(3.5, 10.0) - 4.5).abs() < 1e-9);
        assert!((path.ahead(-0.5, 10.0) - 0.5).abs() < 1e-9);
        assert_eq!(path.ahead(1.0, 100.0), 5.0);
        let piece = path.piece(3.5, 4.5, path.at(3.5).0, path.at(4.5).0);
        assert_eq!(piece.segments.len(), 2);
        assert_eq!(piece.segments[1].end(), point(5.0, 0.0));
    }
}
