//! Linea centrale dei tratti sottili.
//!
//! Le caselle di un tratto si tolgono dal bordo verso l'interno finché resta uno
//! scheletro largo una casella. Restano sempre quelle che hanno il bordo da due
//! parti opposte: così le estremità non si accorciano e gli angoli di una forma
//! non mettono rametti. Attorno agli incroci lo scheletro è storto: lì i tratti si
//! accorciano, e chi prosegue dritto si riunisce.

use std::collections::BTreeMap;

use super::Plotter;
use super::field::{Field, Kind};
use super::strokes::Stroke;
use crate::fit::{Point, point};

/// Una zona larga supera la larghezza massima di questa parte in almeno un punto.
const MARGIN: f64 = 0.15;
/// Estensione minima della parte interna di una zona larga, in metà della larghezza
/// massima: più piccola, è l'incrocio di due linee.
const MIN_CORE: f64 = 1.0;
/// Lo stesso, se vi arrivano almeno due linee.
const MIN_CROSSED_CORE: f64 = 2.5;
/// Una linea larga più o meno quanto la soglia non alterna linea e contorno: dove la
/// supera di meno di [`BARELY`] resta una linea, se il pezzo è più corto di così, in
/// metà della larghezza massima.
const MIN_BARE_CORE: f64 = 16.0;
const BARELY: f64 = 1.3;
/// Coseno tra le direzioni dei bordi più vicini a due caselle accanto, sotto il quale
/// la casella è al centro di un tratto: -1 se i bordi sono opposti, 0 in un angolo
/// retto.
const OPPOSITE: f64 = -0.6;
/// Divisioni di una casella con cui si ordinano le distanze.
const FINE: f64 = 8.0;
/// Due incroci più vicini di così, in somma delle distanze dal bordo, sono uno.
const SAME_JUNCTION: f64 = 0.9;
/// Un rametto che sporge meno di così, in distanze dal bordo, non è un tratto.
const MIN_SPUR: f64 = 0.7;
/// Metà dell'angolo acuto più aperto tra due tratti, in radianti, e margine sulla
/// lunghezza della parte in cui si fondono.
const MAX_SHARP: f64 = 0.7;
const SHARP: f64 = 1.6;
/// Attorno a un incrocio non si usa lo scheletro fino a questa distanza, in
/// distanze dal bordo; la direzione si misura su un tratto lungo il doppio.
const BLUR: f64 = 1.2;
/// Svolta massima di un tratto che attraversa un incrocio, in radianti.
const STRAIGHT: f64 = 0.6;
/// Una punta di una zona larga è una linea se è più lunga di così, in metà della
/// larghezza massima, o se si stringe subito sotto questa parte.
const TIP: f64 = 4.0;
const THIN: f64 = 0.35;
/// Lunghezza di un punto, in spessori della penna.
const DOT: f64 = 0.2;

pub struct Centers {
    pub strokes: Vec<Stroke>,
    /// Caselle da cui si decide a cosa appartengono le altre.
    pub sources: Vec<Kind>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cell {
    Out,
    Body,
    /// Al centro tra due bordi opposti.
    Middle,
    Core,
}

/// I bordi più vicini a due caselle accanto stanno da parti opposte.
fn opposite(field: &Field, i: usize, j: usize) -> bool {
    let (a, b) = (field.feature(i), field.feature(j));
    let (u, v) = (a - field.center(i), b - field.center(j));
    let (m, n) = (u.length(), v.length());
    // Su un bordo la direzione è incerta, e i due punti si seguono lungo il bordo.
    m + n > 0.2 * field.cell
        && u.dot(v) < OPPOSITE * m * n
        && (a - b).dot(u * n - v * m) > 0.5 * field.cell * (u * n - v * m).length()
}

struct Skeleton<'a> {
    field: &'a Field,
    cells: Vec<Cell>,
    /// Parti interne piccole, che potrebbero essere incroci.
    small: Vec<Small>,
}

struct Small {
    cells: Vec<usize>,
    /// Linee che devono arrivarvi perché sia parte di una linea.
    arms: usize,
}

pub fn find(field: &Field, pens: &[Option<u32>], plotter: &Plotter) -> Centers {
    let radius = plotter.max_line / 2.0;
    let mut thin = vec![false; field.labels.len()];
    // Regioni da esaminare: la prima volta tutte quelle da disegnare.
    let mut open: Vec<bool> = pens.iter().map(Option::is_some).collect();
    let mut skeleton = Skeleton {
        field,
        cells: vec![Cell::Out; field.labels.len()],
        small: Vec::new(),
    };
    let mut graph = loop {
        skeleton.find(radius, &thin, &open);
        let mut graph = Graph::new(&skeleton);
        graph.promote_blobs(field, plotter.pen);
        graph.prune(field, plotter);
        let crossings = graph.crossings(&skeleton);
        if crossings.is_empty() {
            break graph;
        }
        open.fill(false);
        for i in crossings {
            thin[i] = true;
            open[field.labels[i] as usize] = true;
        }
    };
    graph.merge_junctions(field);
    let mut sources: Vec<Kind> = skeleton
        .cells
        .iter()
        .map(|&c| {
            if c == Cell::Core {
                Kind::Wide
            } else {
                Kind::Empty
            }
        })
        .collect();
    for edge in &graph.edges {
        let kind = match edge.fate {
            Fate::Kept => Kind::Line,
            Fate::Wide => Kind::Wide,
            Fate::Gone => continue,
        };
        for &i in &edge.cells {
            if sources[i as usize] == Kind::Empty {
                sources[i as usize] = kind;
            }
        }
    }
    let strokes = graph.strokes(&skeleton, pens, plotter);
    Centers { strokes, sources }
}

impl<'a> Skeleton<'a> {
    /// Calcola lo scheletro delle regioni `open`. Le caselle `thin` non sono mai parti
    /// interne.
    fn find(&mut self, radius: f64, thin: &[bool], open: &[bool]) {
        let field = self.field;
        let inside: Vec<u32> = (0..self.cells.len() as u32)
            .filter(|&i| open[field.labels[i as usize] as usize])
            .collect();
        let cells = &mut self.cells;
        inside.iter().for_each(|&i| cells[i as usize] = Cell::Body);
        let (mut tiny, mut small) = (Vec::new(), Vec::new());
        // Le zone larghe partono dai punti più interni.
        for first in inside.iter().map(|&i| i as usize) {
            if cells[first] != Cell::Body
                || thin[first]
                || field.depth(first) < radius * (1.0 + MARGIN)
            {
                continue;
            }
            cells[first] = Cell::Core;
            let mut core = vec![first];
            let mut k = 0;
            while let Some(&i) = core.get(k) {
                k += 1;
                for j in field.around(i) {
                    if j != usize::MAX
                        && cells[j] == Cell::Body
                        && !thin[j]
                        && field.labels[i] == field.labels[j]
                        && field.depth(j) >= radius
                    {
                        cells[j] = Cell::Core;
                        core.push(j);
                    }
                }
            }
            let reach = |axis: fn(Point) -> f64| {
                let all = core.iter().map(|&i| axis(field.center(i)));
                let (low, high) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(v), b.max(v))
                });
                high - low
            };
            let size = reach(|p| p.x).hypot(reach(|p| p.y));
            if size < MIN_CORE * radius {
                tiny.extend(core);
                continue;
            }
            let deepest = core.iter().map(|&i| field.depth(i)).fold(0.0, f64::max);
            let bare = deepest < BARELY * radius && size < MIN_BARE_CORE * radius;
            if bare || size < MIN_CROSSED_CORE * radius {
                small.push(Small {
                    cells: core,
                    arms: if bare { 1 } else { 2 },
                });
            }
        }
        tiny.into_iter().for_each(|i| cells[i] = Cell::Body);
        let w = field.width;
        for i in inside.iter().map(|&i| i as usize) {
            for j in [i + 1, i + w] {
                if j >= cells.len()
                    || (j == i + 1 && j % w == 0)
                    || field.labels[i] != field.labels[j]
                    || matches!(cells[i], Cell::Out | Cell::Core)
                    || matches!(cells[j], Cell::Out | Cell::Core)
                {
                    continue;
                }
                if opposite(field, i, j) {
                    let (a, b) = (field.depth(i), field.depth(j));
                    cells[if b > a { j } else { i }] = Cell::Middle;
                }
            }
        }
        self.small = small;
        self.thin(radius, &inside);
    }

    /// Caselle vicine della stessa regione ancora presenti.
    fn near(&self, i: usize) -> [bool; 8] {
        self.field.around(i).map(|j| {
            j != usize::MAX
                && self.cells[j] != Cell::Out
                && self.field.labels[j] == self.field.labels[i]
        })
    }

    /// Togliere la casella non divide né buca la regione.
    fn simple(near: [bool; 8]) -> bool {
        let count = (0..8)
            .step_by(2)
            .filter(|&k| !near[k] && (near[k + 1] || near[(k + 2) % 8]))
            .count();
        count == 1
    }

    fn thin(&mut self, radius: f64, inside: &[u32]) {
        let field = self.field;
        let key = |i: usize| (field.depth(i) / field.cell * FINE) as usize;
        let last = ((radius * (1.0 + MARGIN)) / field.cell * FINE) as usize + 1;
        let mut levels: Vec<Vec<u32>> = vec![Vec::new(); last + 1];
        for &i in inside {
            if self.cells[i as usize] == Cell::Body {
                levels[key(i as usize).min(last)].push(i);
            }
        }
        let mut level = 0;
        while level <= last {
            let mut k = 0;
            while let Some(&i) = levels[level].get(k) {
                k += 1;
                let i = i as usize;
                if self.cells[i] != Cell::Body || !Self::simple(self.near(i)) {
                    continue;
                }
                self.cells[i] = Cell::Out;
                // Chi le stava attorno può essere diventato superfluo.
                for j in field.around(i) {
                    if j != usize::MAX
                        && self.cells[j] == Cell::Body
                        && field.labels[i] == field.labels[j]
                        && key(j) <= level
                    {
                        levels[level].push(j as u32);
                    }
                }
            }
            level += 1;
        }
        let mut middles: Vec<u32> = inside
            .iter()
            .copied()
            .filter(|&i| matches!(self.cells[i as usize], Cell::Middle | Cell::Body))
            .collect();
        middles.sort_by_key(|&i| (key(i as usize), i));
        for i in middles {
            let near = self.near(i as usize);
            if Self::simple(near) && near.iter().filter(|&&n| n).count() > 1 {
                self.cells[i as usize] = Cell::Out;
            }
        }
    }

    /// Caselle collegate: in diagonale solo se manca un passaggio per lato.
    fn linked(&self, i: usize) -> impl Iterator<Item = usize> + use<'_, 'a> {
        let (around, near) = (self.field.around(i), self.near(i));
        (0..8)
            .filter(move |&k| near[k] && (k % 2 == 0 || !(near[(k + 7) % 8] || near[(k + 1) % 8])))
            .map(move |k| around[k])
    }

    /// Punto a metà tra i due bordi opposti, se la casella li ha.
    fn middle(&self, i: usize) -> Point {
        let field = self.field;
        let center = field.center(i);
        let mut best = (f64::INFINITY, center);
        for j in field.around(i) {
            if j == usize::MAX || field.labels[j] != field.labels[i] || !opposite(field, i, j) {
                continue;
            }
            let middle = (field.feature(i) + field.feature(j)) * 0.5;
            let gap = (middle - center).length();
            if gap < best.0 && gap < 1.5 * field.cell {
                best = (gap, middle);
            }
        }
        best.1
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fate {
    Kept,
    /// Parte di una zona larga.
    Wide,
    Gone,
}

/// Tratto di scheletro tra due nodi, estremi compresi.
struct Edge {
    nodes: [usize; 2],
    cells: Vec<u32>,
    fate: Fate,
    /// Gli estremi toccano una zona larga.
    core: [bool; 2],
}

struct Graph {
    edges: Vec<Edge>,
    /// Casella di ogni nodo, e nodo che lo rappresenta dopo le unioni.
    cells: Vec<u32>,
    merged: Vec<usize>,
}

impl Edge {
    fn length(&self, field: &Field) -> f64 {
        let center = |i: u32| field.center(i as usize);
        let steps = self.cells.windows(2);
        steps.map(|p| (center(p[1]) - center(p[0])).length()).sum()
    }
}

impl Graph {
    fn new(skeleton: &Skeleton) -> Self {
        let field = skeleton.field;
        let live = |i: usize| matches!(skeleton.cells[i], Cell::Body | Cell::Middle);
        let mut nodes: BTreeMap<u32, usize> = BTreeMap::new();
        let mut cells = Vec::new();
        let mut core = vec![];
        let mut seen = vec![false; skeleton.cells.len()];
        let thin = |i: usize| skeleton.linked(i).filter(|&j| live(j));
        let touches = |i: usize| {
            let around = field.around(i);
            around.into_iter().any(|j| {
                j != usize::MAX
                    && skeleton.cells[j] == Cell::Core
                    && field.labels[j] == field.labels[i]
            })
        };
        let all: Vec<usize> = (0..skeleton.cells.len()).filter(|&i| live(i)).collect();
        for &i in &all {
            if thin(i).count() != 2 || touches(i) {
                nodes.insert(i as u32, cells.len());
                cells.push(i as u32);
                core.push(touches(i));
                seen[i] = true;
            }
        }
        let mut edges = Vec::new();
        let follow = |from: usize, to: usize, seen: &mut Vec<bool>| {
            let mut path = vec![from as u32, to as u32];
            let (mut before, mut at) = (from, to);
            while !seen[at] {
                seen[at] = true;
                let Some(next) = thin(at).find(|&j| j != before) else {
                    break;
                };
                path.push(next as u32);
                (before, at) = (at, next);
            }
            path
        };
        for (n, &i) in cells.iter().enumerate() {
            let i = i as usize;
            let mut alone = true;
            for j in thin(i).collect::<Vec<_>>() {
                alone = false;
                // Due nodi accanto si vedono da entrambi i lati.
                if seen[j] && !(nodes.contains_key(&(j as u32)) && j > i) {
                    continue;
                }
                let path = follow(i, j, &mut seen);
                let end = nodes.get(&path[path.len() - 1]).copied().unwrap_or(n);
                edges.push(Edge {
                    nodes: [n, end],
                    core: [core[n], core[end]],
                    cells: path,
                    fate: Fate::Kept,
                });
            }
            if alone {
                edges.push(Edge {
                    nodes: [n, n],
                    core: [core[n]; 2],
                    cells: vec![i as u32],
                    fate: Fate::Kept,
                });
            }
        }
        // Restano gli anelli senza nodi.
        for &i in &all {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            let Some(next) = thin(i).next() else {
                continue;
            };
            let mut path = follow(i, next, &mut seen);
            if path[path.len() - 1] != i as u32 {
                path.push(i as u32);
            }
            let n = cells.len();
            cells.push(i as u32);
            core.push(false);
            edges.push(Edge {
                nodes: [n, n],
                core: [false; 2],
                cells: path,
                fate: Fate::Kept,
            });
        }
        let merged = (0..cells.len()).collect();
        Self {
            edges,
            cells,
            merged,
        }
    }

    fn root(&self, mut n: usize) -> usize {
        while self.merged[n] != n {
            n = self.merged[n];
        }
        n
    }

    fn depth(&self, field: &Field, n: usize) -> f64 {
        field.depth(self.cells[n] as usize)
    }

    /// Estremi dei tratti in ogni nodo: indice del tratto e quale estremo.
    fn ends(&self) -> Vec<Vec<(usize, usize)>> {
        let mut out = vec![Vec::new(); self.cells.len()];
        for (e, edge) in self.edges.iter().enumerate() {
            if edge.fate == Fate::Kept && edge.cells.len() > 1 {
                for k in 0..2 {
                    out[self.root(edge.nodes[k])].push((e, k));
                }
            }
        }
        out
    }

    /// Una forma isolata poco più larga che lunga, e più grande della punta, non è
    /// una linea.
    fn promote_blobs(&mut self, field: &Field, pen: f64) {
        let mut sets: Vec<usize> = (0..self.cells.len()).collect();
        fn find(sets: &mut [usize], mut n: usize) -> usize {
            while sets[n] != n {
                sets[n] = sets[sets[n]];
                n = sets[n];
            }
            n
        }
        for edge in &self.edges {
            let [a, b] = edge.nodes.map(|n| find(&mut sets, n));
            sets[a.max(b)] = a.min(b);
        }
        let mut shapes: BTreeMap<usize, (f64, f64, bool)> = BTreeMap::new();
        for edge in &self.edges {
            let shape = shapes
                .entry(find(&mut sets, edge.nodes[0]))
                .or_insert((0.0, 0.0, false));
            shape.0 += edge.length(field);
            let depths = edge.cells.iter().map(|&i| field.depth(i as usize));
            shape.1 = depths.fold(shape.1, f64::max);
            shape.2 |= edge.core[0] || edge.core[1];
        }
        for edge in &mut self.edges {
            let (length, depth, core) = shapes[&find(&mut sets, edge.nodes[0])];
            if !core && length < 2.0 * depth && 2.0 * depth > 1.5 * pen {
                edge.fate = Fate::Wide;
            }
        }
    }

    /// Toglie i rametti e restituisce alle zone larghe le loro punte.
    fn prune(&mut self, field: &Field, plotter: &Plotter) {
        let radius = plotter.max_line / 2.0;
        for _ in 0..4 {
            let ends = self.ends();
            let mut changed = false;
            let mut left: Vec<usize> = ends.iter().map(Vec::len).collect();
            let mut spurs: Vec<(f64, usize)> = Vec::new();
            for (e, edge) in self.edges.iter().enumerate() {
                if edge.fate != Fate::Kept || edge.nodes[0] == edge.nodes[1] {
                    continue;
                }
                let free = [0, 1].map(|k| ends[edge.nodes[k]].len() == 1 && !edge.core[k]);
                let length = edge.length(field);
                let depths = edge.nodes.map(|n| self.depth(field, n));
                for k in 0..2 {
                    let (tip, base) = (depths[k], depths[1 - k]);
                    if !free[k] || free[1 - k] {
                        continue;
                    }
                    let out = length + tip - base;
                    if edge.core[1 - k] {
                        let middle = field.depth(edge.cells[edge.cells.len() / 2] as usize);
                        if out < radius || (out < TIP * radius && middle >= THIN * radius) {
                            spurs.push((out, e));
                        }
                    } else if out < (MIN_SPUR * base).max(plotter.pen / 2.0)
                        || out < self.sharp(field, &ends[edge.nodes[1 - k]], e) * base
                    {
                        spurs.push((out, e));
                    }
                }
                // Una strozzatura breve tra due zone larghe ne fa parte.
                if edge.core == [true; 2] && length < 2.0 * radius {
                    spurs.push((length, e));
                }
            }
            spurs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for (_, e) in spurs {
                let edge = &mut self.edges[e];
                let core = edge.core[0] || edge.core[1];
                // Di tratti corti che si incontrano ne resta sempre uno.
                if core || edge.nodes.iter().all(|&n| left[n] != 2) {
                    edge.fate = if core { Fate::Wide } else { Fate::Gone };
                    edge.nodes.iter().for_each(|&n| left[n] -= 1);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Caselle delle parti interne piccole a cui arrivano più linee.
    fn crossings(&self, skeleton: &Skeleton) -> Vec<usize> {
        let mut owner: BTreeMap<usize, usize> = BTreeMap::new();
        for (n, core) in skeleton.small.iter().enumerate() {
            owner.extend(core.cells.iter().map(|&i| (i, n)));
        }
        let mut arms = vec![0; skeleton.small.len()];
        if arms.is_empty() {
            return Vec::new();
        }
        for edge in self.edges.iter().filter(|e| e.fate == Fate::Kept) {
            for (k, cell) in [edge.cells[0], edge.cells[edge.cells.len() - 1]]
                .into_iter()
                .enumerate()
            {
                let around = skeleton.field.around(cell as usize);
                let found = around.iter().find_map(|j| owner.get(j));
                if let (true, Some(&n)) = (edge.core[k], found) {
                    arms[n] += 1;
                }
            }
        }
        let cores = skeleton.small.iter().zip(arms);
        cores
            .filter(|(core, arms)| *arms >= core.arms)
            .flat_map(|(core, _)| core.cells.iter().copied())
            .collect()
    }

    /// Due tratti che si incontrano in un angolo acuto si fondono prima del vertice, e
    /// ciò che resta sembra un terzo tratto. Quanto è lungo, in distanze dal bordo
    /// dell'incrocio; zero se i tratti non sono tre.
    fn sharp(&self, field: &Field, ends: &[(usize, usize)], spur: usize) -> f64 {
        let others: Vec<Point> = ends
            .iter()
            .filter(|(e, _)| *e != spur)
            .filter_map(|&(e, k)| {
                let cells = &self.edges[e].cells;
                let n = cells.len() - 1;
                let at = |i: usize| field.center(cells[if k == 0 { i } else { n - i }] as usize);
                let depth = field.depth(cells[if k == 0 { 0 } else { n }] as usize);
                let far = (0..n).find(|&i| (at(i) - at(0)).length() > 3.0 * depth);
                (at(far.unwrap_or(n)) - at(0)).unit()
            })
            .collect();
        let [a, b] = others[..] else {
            return 0.0;
        };
        let half = a.cross(b).atan2(a.dot(b)).abs() / 2.0;
        if half > MAX_SHARP {
            return 0.0;
        }
        (SHARP * (0.5 / half.sin() - 0.5)).min(4.0)
    }

    /// Due tratti che si incrociano danno due nodi vicini: sono un incrocio solo.
    fn merge_junctions(&mut self, field: &Field) {
        let ends = self.ends();
        for e in 0..self.edges.len() {
            let edge = &self.edges[e];
            let [a, b] = edge.nodes;
            if edge.fate != Fate::Kept || a == b || ends[a].len() < 3 || ends[b].len() < 3 {
                continue;
            }
            let reach = self.depth(field, a) + self.depth(field, b);
            if edge.length(field) < SAME_JUNCTION * reach {
                let (a, b) = (self.root(a), self.root(b));
                self.merged[a.max(b)] = a.min(b);
                self.edges[e].fate = Fate::Gone;
            }
        }
    }

    fn strokes(&self, skeleton: &Skeleton, pens: &[Option<u32>], plotter: &Plotter) -> Vec<Stroke> {
        let field = skeleton.field;
        let mut lines: Vec<Vec<Point>> = self
            .edges
            .iter()
            .map(|edge| {
                let cells = edge.cells.iter();
                cells.map(|&i| skeleton.middle(i as usize)).collect()
            })
            .collect();
        let pen = |edge: &Edge| {
            let region = field.labels[edge.cells[0] as usize];
            pens[region as usize].map(|pen| (pen, region))
        };
        // Tratti aggiunti agli incroci.
        let mut links: Vec<Stroke> = Vec::new();
        for ends in self.ends() {
            if ends.len() < 2 {
                continue;
            }
            let Some((pen, region)) = pen(&self.edges[ends[0].0]) else {
                continue;
            };
            let depth = ends
                .iter()
                .map(|&(e, k)| self.depth(field, self.edges[e].nodes[k]))
                .fold(0.0, f64::max);
            let places: Vec<Point> = ends
                .iter()
                .map(|&(e, k)| {
                    field.center(
                        self.edges[e].cells[if k == 0 {
                            0
                        } else {
                            self.edges[e].cells.len() - 1
                        }] as usize,
                    )
                })
                .collect();
            let center =
                places.iter().fold(Point::default(), |a, &b| a + b) * (1.0 / places.len() as f64);
            let arms: Vec<Arm> = ends
                .iter()
                .map(|&(e, k)| Arm::cut(&mut lines[e], k, center, depth * BLUR))
                .collect();
            for (from, to) in connect(&arms, center, depth) {
                links.push(Stroke {
                    pen,
                    region,
                    points: vec![from, to],
                });
            }
        }
        let mut out = Vec::new();
        for (edge, points) in self.edges.iter().zip(lines) {
            let (Fate::Kept, Some((pen, region))) = (edge.fate, pen(edge)) else {
                continue;
            };
            let mut points = points;
            if let [p] = points[..] {
                points.push(p + point(DOT * plotter.pen, 0.0));
            }
            if points.len() > 1 {
                out.push(Stroke {
                    pen,
                    region,
                    points,
                });
            }
        }
        out.extend(links);
        out
    }
}

/// Estremità di un tratto accorciato attorno a un incrocio, con la direzione in cui
/// se ne allontana.
struct Arm {
    at: Point,
    direction: Point,
}

impl Arm {
    fn cut(line: &mut Vec<Point>, end: usize, center: Point, blur: f64) -> Self {
        if end == 1 {
            line.reverse();
        }
        // Dell'altra metà si occupa l'altro estremo.
        let most = line.len() / 2;
        let far = |p: &Point| (*p - center).length() > blur;
        let keep = line.iter().position(far).unwrap_or(most).min(most);
        line.drain(..keep);
        let at = line[0];
        let next = line
            .iter()
            .find(|p| (**p - at).length() > blur.max(1e-6) * 2.0)
            .unwrap_or(&line[line.len() - 1]);
        let direction = (*next - at)
            .unit()
            .or((at - center).unit())
            .unwrap_or_default();
        if end == 1 {
            line.reverse();
        }
        Self { at, direction }
    }
}

/// Segmenti che uniscono i tratti di un incrocio: prima chi prosegue dritto, poi
/// gli altri, fino alla linea che incontrano.
fn connect(arms: &[Arm], center: Point, depth: f64) -> Vec<(Point, Point)> {
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for a in 0..arms.len() {
        for b in a + 1..arms.len() {
            let turn = |u: Point, v: Point| u.cross(v).atan2(u.dot(v)).abs();
            let (p, q) = (&arms[a], &arms[b]);
            let mut angle = turn(p.direction * -1.0, q.direction);
            // Due tratti paralleli ma scostati non sono lo stesso.
            if let Some(across) = (q.at - p.at).unit() {
                angle = angle.max(turn(across, q.direction));
            }
            if angle < STRAIGHT || arms.len() == 2 {
                pairs.push((angle, a, b));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut free = vec![true; arms.len()];
    let mut through: Vec<(Point, Point)> = Vec::new();
    for (_, a, b) in pairs {
        if free[a] && free[b] {
            (free[a], free[b]) = (false, false);
            through.push((arms[a].at, arms[b].at));
        }
    }
    if through.len() == 1 && arms.len() == 2 {
        // Un angolo, non un incrocio: il vertice è dove i due lati si incontrano.
        let corner = meet(&arms[0], &arms[1], center, depth);
        return corner.map_or(through, |c| vec![(arms[0].at, c), (c, arms[1].at)]);
    }
    let rest: Vec<&Arm> = arms
        .iter()
        .zip(&free)
        .filter_map(|(arm, &free)| free.then_some(arm))
        .collect();
    let target = |arm: &Arm| {
        let hit = |&(a, b): &(Point, Point)| {
            let p = intersection(arm.at, arm.direction, a, b - a)?;
            let along = (b - a).dot(p - a) / (b - a).dot(b - a).max(1e-12);
            ((-0.5..=1.5).contains(&along) && (p - center).length() < 3.0 * depth).then(|| {
                let t = along.clamp(0.0, 1.0);
                a + (b - a) * t
            })
        };
        through
            .iter()
            .filter_map(hit)
            .min_by(|a, b| (*a - arm.at).length().total_cmp(&(*b - arm.at).length()))
    };
    let common = || {
        let mut sum = Point::default();
        let mut count = 0.0;
        for (i, a) in rest.iter().enumerate() {
            for b in &rest[i + 1..] {
                if let Some(p) = meet(a, b, center, depth) {
                    sum = sum + p;
                    count += 1.0;
                }
            }
        }
        if count > 0.0 {
            sum * (1.0 / count)
        } else {
            center
        }
    };
    let common = common();
    let mut out = through.clone();
    for arm in rest {
        out.push((arm.at, target(arm).unwrap_or(common)));
    }
    out
}

/// Dove si incontrano le rette di due tratti, se è vicino all'incrocio.
fn meet(a: &Arm, b: &Arm, center: Point, depth: f64) -> Option<Point> {
    let p = intersection(a.at, a.direction, b.at, b.direction)?;
    // Più l'angolo è acuto, più il vertice è lontano.
    let turn = a
        .direction
        .cross(b.direction)
        .atan2(a.direction.dot(b.direction));
    let reach = (0.5 / (turn / 2.0).sin().abs().max(0.1)).max(1.5);
    ((p - center).length() < reach * depth).then_some(p)
}

/// Incontro di due rette, se non sono quasi parallele.
fn intersection(p: Point, along: Point, q: Point, other: Point) -> Option<Point> {
    let cross = along.cross(other);
    if cross.abs() < 0.15 * along.length() * other.length() {
        return None;
    }
    Some(p + along * ((q - p).cross(other) / cross))
}
