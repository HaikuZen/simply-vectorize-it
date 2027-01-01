//! Mappa planare dei confini.
//!
//! Il confine tra due regioni è una sola catena, percorsa in un verso da una e
//! nel verso opposto dall'altra. Le catene si incontrano nei nodi, cioè nei
//! vertici del reticolo in cui si toccano almeno tre regioni.

use crate::regions::{Regions, Saddle};

pub const OUTSIDE: u32 = 0;
const NO_NODE: u32 = u32::MAX;

/// Punto del reticolo, tra le celle.
pub type Vertex = (u32, u32);

/// Catena di lati unitari del reticolo tra due nodi, oppure chiusa.
pub struct Chain {
    /// In una catena chiusa il primo punto è ripetuto in fondo.
    pub points: Vec<Vertex>,
    pub left: u32,
    pub right: u32,
    /// Nodi agli estremi; `None` se la catena è chiusa.
    pub ends: Option<[u32; 2]>,
}

/// Catena percorsa in avanti o all'indietro.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Step {
    pub chain: u32,
    pub reversed: bool,
}

/// Giro completo attorno a una regione, che resta sempre a sinistra.
pub struct Loop {
    pub region: u32,
    pub steps: Vec<Step>,
    /// Il contorno esterno, distinto dai fori.
    pub outer: bool,
    /// Gruppo di catene collegate a cui appartiene.
    pub group: u32,
}

pub struct Topology {
    pub chains: Vec<Chain>,
    pub nodes: Vec<Vertex>,
    pub loops: Vec<Loop>,
    pub groups: usize,
}

/// Direzioni: destra, giù, sinistra, su.
const MOVES: [(i64, i64); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

struct Grid<'a> {
    regions: &'a Regions,
}

impl Grid<'_> {
    fn label(&self, x: i64, y: i64) -> u32 {
        let (w, h) = (self.regions.width as i64, self.regions.height as i64);
        if x < 0 || y < 0 || x >= w || y >= h {
            OUTSIDE
        } else {
            self.regions.labels[(y * w + x) as usize]
        }
    }

    /// Regioni delle quattro celle attorno a un vertice: sopra a sinistra, sopra
    /// a destra, sotto a sinistra e sotto a destra.
    fn cells(&self, (x, y): Vertex) -> [u32; 4] {
        let (w, h) = (self.regions.width, self.regions.height);
        let (column, row) = (x as usize, y as usize);
        if (1..w).contains(&column) && (1..h).contains(&row) {
            let i = row * w + column;
            let labels = &self.regions.labels;
            return [labels[i - w - 1], labels[i - w], labels[i - 1], labels[i]];
        }
        let (x, y) = (i64::from(x), i64::from(y));
        [(x - 1, y - 1), (x, y - 1), (x - 1, y), (x, y)].map(|(x, y)| self.label(x, y))
    }

    /// Regioni a sinistra e a destra del lato che esce da un vertice.
    fn sides(&self, v: Vertex, direction: usize) -> (u32, u32) {
        let [above_left, above_right, below_left, below_right] = self.cells(v);
        match direction {
            0 => (above_right, below_right),
            1 => (below_right, below_left),
            2 => (below_left, above_left),
            _ => (above_left, above_right),
        }
    }

    fn has_edge(&self, v: Vertex, direction: usize) -> bool {
        let (left, right) = self.sides(v, direction);
        left != right
    }

    fn index(&self, (x, y): Vertex) -> usize {
        y as usize * (self.regions.width + 1) + x as usize
    }

    fn degree(&self, v: Vertex) -> usize {
        let [a, b, c, d] = self.cells(v);
        [b != d, d != c, c != a, a != b]
            .map(usize::from)
            .iter()
            .sum()
    }

    fn is_node(&self, v: Vertex) -> bool {
        self.degree(v) > 2 && self.regions.saddles[self.index(v)] == Saddle::None
    }

    /// Prosegue oltre un vertice che non è un nodo, arrivando in `direction`.
    fn turn(&self, v: Vertex, direction: usize) -> usize {
        let back = (direction + 2) % 4;
        match self.regions.saddles[self.index(v)] {
            // Le celle unite restano dalla stessa parte di ciascuna curva.
            Saddle::Main => [3, 2, 1, 0][back],
            Saddle::Anti => [1, 0, 3, 2][back],
            Saddle::None => (0..4)
                .find(|&d| d != back && self.has_edge(v, d))
                .unwrap_or(back),
        }
    }
}

pub fn build(regions: &Regions) -> Topology {
    let grid = Grid { regions };
    let (w, h) = (regions.width as u32, regions.height as u32);
    let vertices = || (0..=h).flat_map(move |y| (0..=w).map(move |x| (x, y)));
    let mut node_at = vec![NO_NODE; (regions.width + 1) * (regions.height + 1)];
    let mut nodes = Vec::new();
    for v in vertices().filter(|&v| grid.is_node(v)) {
        node_at[grid.index(v)] = nodes.len() as u32;
        nodes.push(v);
    }

    // Lati già percorsi: un bit per direzione, a partire da ciascun vertice.
    let mut visited = vec![0u8; node_at.len()];
    let mut chains = Vec::new();
    // Per ogni nodo, il passo che esce in ciascuna direzione.
    let mut exits: Vec<[Option<Step>; 4]> = vec![[None; 4]; nodes.len()];
    let mut trace = |start: Vertex, first: usize, visited: &mut Vec<u8>| {
        let (left, right) = grid.sides(start, first);
        let (mut v, mut direction) = (start, first);
        let mut points = vec![start];
        let id = chains.len() as u32;
        let step = |reversed| Step {
            chain: id,
            reversed,
        };
        let ends = loop {
            visited[grid.index(v)] |= 1 << direction;
            let (dx, dy) = MOVES[direction];
            v = ((i64::from(v.0) + dx) as u32, (i64::from(v.1) + dy) as u32);
            let back = (direction + 2) % 4;
            visited[grid.index(v)] |= 1 << back;
            points.push(v);
            let node = node_at[grid.index(v)];
            if node != NO_NODE {
                let from = node_at[grid.index(start)];
                exits[from as usize][first] = Some(step(false));
                exits[node as usize][back] = Some(step(true));
                break Some([from, node]);
            }
            direction = grid.turn(v, direction);
            if v == start && direction == first {
                break None;
            }
        };
        chains.push(Chain {
            points,
            left,
            right,
            ends,
        });
    };
    for &node in &nodes {
        for d in 0..4 {
            if grid.has_edge(node, d) && visited[grid.index(node)] & (1 << d) == 0 {
                trace(node, d, &mut visited);
            }
        }
    }
    // Restano solo le catene chiuse, senza nodi.
    for v in vertices() {
        if grid.degree(v) == 0 {
            continue;
        }
        for d in 0..4 {
            if grid.has_edge(v, d) && visited[grid.index(v)] & (1 << d) == 0 {
                trace(v, d, &mut visited);
            }
        }
    }

    let (group_of, groups) = group(&chains, nodes.len());
    let loops = walk(&chains, &exits, &group_of);
    Topology {
        chains,
        nodes,
        loops,
        groups,
    }
}

/// Numera i gruppi di catene collegate attraverso i nodi.
fn group(chains: &[Chain], nodes: usize) -> (Vec<u32>, usize) {
    let mut incident = vec![Vec::new(); nodes];
    for (i, chain) in chains.iter().enumerate() {
        for &end in chain.ends.iter().flatten() {
            incident[end as usize].push(i);
        }
    }
    let mut group_of = vec![u32::MAX; chains.len()];
    let mut groups = 0;
    for first in 0..chains.len() {
        if group_of[first] != u32::MAX {
            continue;
        }
        group_of[first] = groups;
        let mut queue = vec![first];
        while let Some(chain) = queue.pop() {
            for &end in chains[chain].ends.iter().flatten() {
                for &next in &incident[end as usize] {
                    if group_of[next] == u32::MAX {
                        group_of[next] = groups;
                        queue.push(next);
                    }
                }
            }
        }
        groups += 1;
    }
    (group_of, groups as usize)
}

fn walk(chains: &[Chain], exits: &[[Option<Step>; 4]], group_of: &[u32]) -> Vec<Loop> {
    let left = |s: Step| {
        let chain = &chains[s.chain as usize];
        if s.reversed { chain.right } else { chain.left }
    };
    let slot = |s: Step| s.chain as usize * 2 + usize::from(s.reversed);
    let mut done = vec![false; chains.len() * 2];
    let mut loops = Vec::new();
    for i in 0..done.len() {
        let first = Step {
            chain: (i / 2) as u32,
            reversed: i % 2 == 1,
        };
        let region = left(first);
        if done[i] || region == OUTSIDE {
            continue;
        }
        let mut steps = Vec::new();
        let mut step = first;
        let mut area = 0;
        loop {
            done[slot(step)] = true;
            steps.push(step);
            let chain = &chains[step.chain as usize];
            let signed = twice_area(&chain.points);
            area += if step.reversed { -signed } else { signed };
            let Some(ends) = chain.ends else { break };
            let node = ends[usize::from(!step.reversed)];
            // Le regioni attorno a un nodo sono tutte diverse: una sola uscita
            // ha la stessa regione a sinistra.
            let next = exits[node as usize]
                .iter()
                .flatten()
                .copied()
                .find(|&s| left(s) == region && !done[slot(s)]);
            match next {
                Some(next) => step = next,
                None => break,
            }
        }
        loops.push(Loop {
            region,
            steps,
            // Con y verso il basso e la regione a sinistra, il contorno esterno
            // ha area negativa.
            outer: area < 0,
            group: group_of[first.chain as usize],
        });
    }
    loops
}

/// Contributo di una catena al doppio dell'area con segno.
fn twice_area(points: &[Vertex]) -> i64 {
    points
        .windows(2)
        .map(|p| {
            let [(ax, ay), (bx, by)] = [p[0], p[1]].map(|(x, y)| (i64::from(x), i64::from(y)));
            ax * by - bx * ay
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::Indexed;
    use crate::regions::segment;

    fn topology(rows: &[&str]) -> (Regions, Topology) {
        let pixels = rows
            .iter()
            .flat_map(|r| r.bytes().map(|b| u16::from(b - b'0')))
            .collect();
        let palette = vec![[0, 0, 0, 255]; 10];
        let mut indexed = Indexed { palette, pixels };
        let regions = segment(&mut indexed, rows[0].len(), rows.len(), 1);
        let topology = build(&regions);
        (regions, topology)
    }

    /// Invarianti validi per qualunque immagine: ogni catena separa due regioni
    /// ed è percorsa una volta per verso, ogni regione ha un solo contorno
    /// esterno e l'area racchiusa coincide con i pixel.
    fn check(rows: &[&str]) -> Topology {
        let (regions, t) = topology(rows);
        let mut uses = vec![0; t.chains.len()];
        let mut area = vec![0i64; regions.areas.len()];
        let mut outer = vec![0; regions.areas.len()];
        for l in &t.loops {
            outer[l.region as usize] += i32::from(l.outer);
            for s in &l.steps {
                uses[s.chain as usize] += 1;
                let signed = twice_area(&t.chains[s.chain as usize].points);
                area[l.region as usize] += if s.reversed { signed } else { -signed };
            }
        }
        for (chain, uses) in t.chains.iter().zip(uses) {
            assert_ne!(chain.left, chain.right);
            let inside = chain.left != OUTSIDE && chain.right != OUTSIDE;
            assert_eq!(uses, if inside { 2 } else { 1 });
        }
        for r in 1..regions.areas.len() {
            assert_eq!(outer[r], 1, "regione {r}");
            assert_eq!(area[r], i64::from(regions.areas[r]) * 2, "regione {r}");
        }
        t
    }

    #[test]
    fn boundaries_are_shared() {
        // Un quadrato isolato: il bordo dell'immagine e una catena chiusa.
        let t = check(&["0000", "0110", "0110", "0000"]);
        assert_eq!((t.chains.len(), t.nodes.len(), t.groups), (2, 0, 2));
        // Tre regioni che si incontrano in un punto interno.
        let t = check(&["0011", "0011", "2222", "2222"]);
        assert_eq!((t.chains.len(), t.nodes.len(), t.groups), (6, 4, 1));
        // Quattro regioni in un nodo di grado quattro.
        let t = check(&["01", "23"]);
        assert_eq!((t.chains.len(), t.nodes.len()), (8, 5));
    }

    #[test]
    fn invariants_hold_on_noise() {
        let mut state = 7u32;
        for colors in 2..6 {
            let rows: Vec<String> = (0..24)
                .map(|_| {
                    (0..31)
                        .map(|_| {
                            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                            char::from(b'0' + ((state >> 16) % colors) as u8)
                        })
                        .collect()
                })
                .collect();
            check(&rows.iter().map(String::as_str).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_ring_has_a_hole() {
        let t = check(&["00000", "01110", "01010", "01110", "00000"]);
        let holes = t.loops.iter().filter(|l| !l.outer).count();
        assert_eq!(holes, 2);
    }
}
