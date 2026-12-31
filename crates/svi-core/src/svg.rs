//! Scrittura dell'SVG.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::Options;
use crate::fit::{Curve, Point, Segment};
use crate::regions::Regions;
use crate::topology::{OUTSIDE, Topology};

pub fn write(
    regions: &Regions,
    palette: &[[u8; 4]],
    topology: &Topology,
    curves: &[Curve],
    options: &Options,
) -> String {
    let layers = Layers::new(regions, palette, topology);
    let format = Format::new(options.precision);
    // Ogni catena si arrotonda una volta sola: i due lati restano identici.
    let forward: Vec<Curve> = curves.iter().map(|c| format.round(c)).collect();
    let backward: Vec<Curve> = forward.iter().map(Curve::reversed).collect();

    let (w, h) = (regions.width, regions.height);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">\n"
    );
    let mut seams = if options.seal_seams {
        layers.seams()
    } else {
        BTreeMap::new()
    };
    let same_style =
        |a: &Shape, b: &Shape| a.depth == b.depth && options.group_by_color && a.color == b.color;
    let shapes = layers.shapes();
    let mut depth = None;
    for group in shapes.chunk_by(same_style) {
        if depth != Some(group[0].depth) {
            depth = Some(group[0].depth);
            for ([r, g, b, _], chains) in seams.remove(&group[0].depth).unwrap_or_default() {
                let _ = write!(
                    out,
                    "<path fill=\"none\" stroke=\"#{r:02x}{g:02x}{b:02x}\" d=\""
                );
                for chain in chains {
                    let curve = &forward[chain];
                    format.command(&mut out, 'M', &[curve.start]);
                    format.segments(&mut out, curve);
                }
                out.push_str("\"/>\n");
            }
        }
        let style = style(group[0].color);
        if group.len() > 1 {
            let _ = writeln!(out, "<g {style}>");
        }
        for shape in group {
            out.push_str("<path ");
            if group.len() == 1 {
                let _ = write!(out, "{style} ");
            }
            out.push_str("d=\"");
            for &index in &shape.loops {
                for (i, step) in topology.loops[index].steps.iter().enumerate() {
                    let source = if step.reversed { &backward } else { &forward };
                    let curve = &source[step.chain as usize];
                    if i == 0 {
                        format.command(&mut out, 'M', &[curve.start]);
                    }
                    format.segments(&mut out, curve);
                }
                out.push('Z');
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
    color: [u8; 4],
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
    palette: &'a [[u8; 4]],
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
    fn new(regions: &'a Regions, palette: &'a [[u8; 4]], topology: &'a Topology) -> Self {
        let count = regions.colors.len();
        let mut layers = Self {
            regions,
            palette,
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
        self.palette[usize::from(self.regions.colors[region as usize])]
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
                    color: self.color(r),
                    loops: self.outer[r as usize].into_iter().chain(kept).collect(),
                }
            })
            .collect()
    }

    /// Catene tra due regioni opache affiancate, per livello e colore. Vanno
    /// tracciate sotto entrambe: i due bordi sfumati si mescolano così tra loro
    /// e non con lo sfondo.
    fn seams(&self) -> BTreeMap<u32, BTreeMap<[u8; 4], Vec<usize>>> {
        let mut group_of = vec![0; self.topology.chains.len()];
        for l in &self.topology.loops {
            for step in &l.steps {
                group_of[step.chain as usize] = l.group as usize;
            }
        }
        let mut out: BTreeMap<u32, BTreeMap<[u8; 4], Vec<usize>>> = BTreeMap::new();
        for (i, chain) in self.topology.chains.iter().enumerate() {
            let sides = [chain.left, chain.right];
            let solid = |r: u32| r != OUTSIDE && self.color(r)[3] == 255;
            let group = group_of[i];
            let layered = self.covered(group) && sides.contains(&self.parent[group]);
            if layered || !sides.into_iter().all(solid) {
                continue;
            }
            let [a, b] = sides.map(|r| (self.regions.areas[r as usize], r));
            let depth = sides.map(|r| self.depth[r as usize]);
            out.entry(depth[0].min(depth[1]))
                .or_default()
                .entry(self.color(a.max(b).1))
                .or_default()
                .push(i);
        }
        out
    }
}

fn style([r, g, b, a]: [u8; 4]) -> String {
    let mut out = format!("fill=\"#{r:02x}{g:02x}{b:02x}\"");
    if a < 255 {
        let _ = write!(out, " fill-opacity=\"{:.3}\"", f64::from(a) / 255.0);
    }
    out
}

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
                })
                .collect(),
        }
    }

    fn segments(&self, out: &mut String, curve: &Curve) {
        for segment in &curve.segments {
            match *segment {
                Segment::Line(p) => self.command(out, 'L', &[p]),
                Segment::Cubic(a, b, p) => self.command(out, 'C', &[a, b, p]),
            }
        }
    }

    /// Coordinate assolute: quelle relative accumulerebbero arrotondamenti
    /// diversi sui due lati di un confine.
    fn command(&self, out: &mut String, letter: char, points: &[Point]) {
        out.push(letter);
        for (i, value) in points.iter().flat_map(|p| [p.x, p.y]).enumerate() {
            let mut text = format!("{value:.*}", self.digits);
            if text.contains('.') {
                text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
            }
            if text == "-0" {
                text = "0".to_owned();
            }
            if i > 0 && !text.starts_with('-') {
                out.push(' ');
            }
            out.push_str(&text);
        }
    }
}
