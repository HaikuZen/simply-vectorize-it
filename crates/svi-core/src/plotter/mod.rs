//! Disegno a sole linee per un plotter a penna, in millimetri.
//!
//! Dai confini già adattati si ricava una griglia con la distanza dal bordo più
//! vicino ([`field`]). Dove una forma è più stretta della larghezza massima resta
//! la sua linea centrale ([`centers`]), altrove il contorno ([`borders`]) e, se
//! richiesto, il retino ([`hatching`]). Le linee si uniscono, si semplificano e si
//! ordinano ([`strokes`]); ogni colore è un livello, cioè una penna.

mod borders;
mod centers;
mod field;
mod hatching;
mod strokes;

use std::fmt::Write as _;

use crate::Error;
use crate::color::{Perceptual, distance_sq, perceptual};
use crate::fit::{Curve, Point, Segment};
use crate::path::Pen;
use crate::regions::Regions;
use crate::topology::{OUTSIDE, Topology};
use field::Field;
use strokes::Stroke;

/// Come riempire le zone più larghe di una linea.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hatch {
    /// Solo il contorno.
    #[default]
    None,
    /// Linee parallele.
    Lines,
    /// Due serie di linee, perpendicolari.
    Cross,
}

/// Parametri del disegno per plotter. Le misure sono in millimetri.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plotter {
    /// Larghezza del disegno, da 10 a 2000.
    pub width: f64,
    /// Spessore della penna, da 0,05 a 5.
    pub pen: f64,
    /// Fino a questa larghezza un tratto è una linea sola al centro, oltre è un
    /// contorno. Da 0 a 50; zero dà solo contorni.
    pub max_line: f64,
    pub hatch: Hatch,
    /// Distanza tra le linee del retino per il colore più scuro, da 0,1 a 50; nei
    /// colori chiari si allarga.
    pub hatch_step: f64,
    /// Angolo del retino, in gradi.
    pub hatch_angle: f64,
}

impl Default for Plotter {
    fn default() -> Self {
        Self {
            width: 200.0,
            pen: 0.5,
            max_line: 1.5,
            hatch: Hatch::None,
            hatch_step: 1.5,
            hatch_angle: 45.0,
        }
    }
}

impl Plotter {
    pub(crate) fn check(&self) -> Result<(), Error> {
        let limits = [
            (
                self.width,
                10.0..=2000.0,
                "la larghezza del disegno va da 10 a 2000 mm",
            ),
            (
                self.pen,
                0.05..=5.0,
                "lo spessore della penna va da 0,05 a 5 mm",
            ),
            (
                self.max_line,
                0.0..=50.0,
                "la larghezza massima della linea va da 0 a 50 mm",
            ),
            (
                self.hatch_step,
                0.1..=50.0,
                "il passo del retino va da 0,1 a 50 mm",
            ),
            (
                self.hatch_angle,
                -360.0..=360.0,
                "l'angolo del retino va da -360 a 360 gradi",
            ),
        ];
        match limits
            .into_iter()
            .find(|(value, range, _)| !range.contains(value))
        {
            Some((.., message)) => Err(Error::InvalidOption(message)),
            None => Ok(()),
        }
    }

    /// Scarto massimo tra una linea e quella semplificata.
    fn tolerance(&self) -> f64 {
        self.pen / 5.0
    }
}

/// Quanto lavoro chiede un disegno al plotter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlotStats {
    /// Lunghezza disegnata e spostamenti a penna alzata, in millimetri.
    pub drawn: u64,
    pub travel: u64,
    /// Linee staccate: la penna si alza una volta per ognuna.
    pub strokes: u32,
    pub segments: u32,
    pub pens: u32,
}

/// Un colore più vicino di così a quello del foglio non si disegna.
const SAME_AS_PAPER: f32 = 0.06;
/// Parte del bordo dell'immagine che un colore deve occupare per essere il foglio.
const PAPER_BORDER: f64 = 0.5;
/// Il retino di un colore chiaro si allarga al massimo di tanto.
const MAX_SPREAD: f64 = 4.0;
/// Una linea fino a questa lunghezza si toglie se ogni suo punto è così vicino a
/// un'altra linea della stessa penna. In spessori della penna.
const COVERED: f64 = 4.0;
const NEAR: f64 = 0.8;
/// Interruzione massima di una linea che prosegue dritta, in spessori della penna.
const GAP: f64 = 3.0;
/// Lato di un foro del foglio che la penna chiude, in spessori della penna.
const MIN_HOLE: f64 = 1.5;
/// Angolo tra i retini di due penne successive, in gradi.
const TURN: f64 = 15.0;

/// Colori che servono, dal più chiaro al più scuro.
struct Pens {
    /// Penna di ogni regione.
    of: Vec<Option<u32>>,
    colors: Vec<[u8; 4]>,
    /// Quanto ogni penna è scura rispetto al foglio, da 0 a 1.
    darkness: Vec<f64>,
}

fn opaque(c: [u8; 4]) -> [u8; 4] {
    let mix =
        |v: u8| ((u32::from(v) * u32::from(c[3]) + 255 * (255 - u32::from(c[3]))) / 255) as u8;
    [mix(c[0]), mix(c[1]), mix(c[2]), 255]
}

impl Pens {
    fn new(regions: &Regions, palette: &[[u8; 4]]) -> Self {
        let colors: Vec<[u8; 4]> = palette.iter().map(|&c| opaque(c)).collect();
        let seen: Vec<Perceptual> = colors.iter().map(|&c| perceptual(c)).collect();
        let paper = paper(regions, &seen);
        let drawn = |c: u16| {
            palette[usize::from(c)][3] > 0
                && distance_sq(&seen[usize::from(c)], &paper).sqrt() > SAME_AS_PAPER
        };
        let mut used: Vec<u16> = regions.colors[1..]
            .iter()
            .copied()
            .filter(|&c| drawn(c))
            .collect();
        used.sort_unstable();
        used.dedup();
        let light = |c: u16| seen[usize::from(c)][0];
        used.sort_by(|&a, &b| light(b).total_cmp(&light(a)).then(a.cmp(&b)));
        let of = std::iter::once(None)
            .chain(
                regions.colors[1..]
                    .iter()
                    .map(|c| used.iter().position(|u| u == c).map(|i| i as u32)),
            )
            .collect();
        let darkness = |&c: &u16| f64::from(distance_sq(&seen[usize::from(c)], &paper).sqrt());
        Self {
            of,
            darkness: used.iter().map(darkness).collect(),
            colors: used.iter().map(|&c| colors[usize::from(c)]).collect(),
        }
    }
}

/// Colore del foglio: quello che occupa gran parte del bordo, altrimenti bianco.
fn paper(regions: &Regions, seen: &[Perceptual]) -> Perceptual {
    let (w, h) = (regions.width, regions.height);
    let mut counts = vec![0usize; seen.len()];
    let sides = (0..w)
        .flat_map(|x| [x, (h - 1) * w + x])
        .chain((0..h).flat_map(|y| [y * w, y * w + w - 1]));
    for i in sides {
        counts[usize::from(regions.colors[regions.labels[i] as usize])] += 1;
    }
    let most = (0..counts.len()).max_by_key(|&c| (counts[c], usize::MAX - c));
    most.filter(|&c| counts[c] as f64 >= PAPER_BORDER * (2 * (w + h)) as f64)
        .map_or_else(|| perceptual([255; 4]), |c| seen[c])
}

/// Chiude i fori di foglio troppo piccoli per la penna. Restituisce le chiavi con cui
/// raggruppare le regioni, se ce n'è qualcuno.
pub fn closed_holes(
    regions: &Regions,
    palette: &[[u8; 4]],
    plotter: &Plotter,
) -> Option<(Vec<u16>, Vec<u32>)> {
    let (w, h) = (regions.width, regions.height);
    let scale = plotter.width / w as f64;
    let smallest = (MIN_HOLE * plotter.pen / scale).powi(2);
    let pens = Pens::new(regions, palette);
    let count = regions.colors.len();
    let tiny = |r: usize| r > 0 && pens.of[r].is_none() && f64::from(regions.areas[r]) < smallest;
    // Unica regione attorno a ogni foro: `None` prima di incontrarla, l'esterno se
    // sono più di una.
    let mut around: Vec<Option<u32>> = vec![None; count];
    let mut touch = |a: u32, b: u32| {
        if a != b && tiny(a as usize) {
            let old = around[a as usize].get_or_insert(b);
            if *old != b {
                *old = OUTSIDE;
            }
        }
    };
    for (i, &a) in regions.labels.iter().enumerate() {
        let right = (i % w + 1 < w).then(|| regions.labels[i + 1]);
        let below = (i / w + 1 < h).then(|| regions.labels[i + w]);
        for b in [right, below].into_iter().flatten() {
            touch(a, b);
            touch(b, a);
        }
    }
    let mut keys: Vec<u32> = (0..count as u32).collect();
    let mut colors = regions.colors.clone();
    let mut found = false;
    for (r, outer) in around.into_iter().enumerate() {
        if let Some(outer) = outer.filter(|&o| o != OUTSIDE && pens.of[o as usize].is_some()) {
            (keys[r], colors[r]) = (outer, regions.colors[outer as usize]);
            found = true;
        }
    }
    found.then_some((colors, keys))
}

/// Scrive il disegno. Le curve sono quelle delle catene di `topology`.
pub fn draw(
    regions: &Regions,
    palette: &[[u8; 4]],
    topology: &Topology,
    curves: &[Curve],
    plotter: &Plotter,
    precision: u8,
) -> (String, PlotStats) {
    let scale = plotter.width / regions.width as f64;
    let height = regions.height as f64 * scale;
    let pens = Pens::new(regions, palette);
    let field = Field::new(topology, curves, scale, [plotter.width, height], plotter);
    let mut centers = centers::find(&field, &pens.of, plotter);
    let kinds = field.kinds(&centers);
    let borders = borders::find(&field, topology, &pens, &kinds, plotter);
    borders.trim(&mut centers.strokes);
    let mut lines = centers.strokes;
    lines.extend(borders.strokes);
    let mut layers: Vec<[Vec<Path>; 2]> = pens.colors.iter().map(|_| Default::default()).collect();
    if plotter.hatch != Hatch::None {
        let darkest = pens.darkness.iter().copied().fold(0.0, f64::max);
        for stroke in hatching::find(&field, &kinds, &pens.of, plotter, |pen| {
            let spread = (darkest / pens.darkness[pen]).clamp(1.0, MAX_SPREAD);
            let angle = plotter.hatch_angle + TURN * (pens.colors.len() - 1 - pen) as f64;
            (plotter.hatch_step * spread, angle)
        }) {
            layers[stroke.pen as usize][0].push(Path::straight(&stroke));
        }
    }
    let joined = strokes::join(lines, plotter.pen / 2.0);
    let joined = strokes::bridge(joined, GAP * plotter.pen, 2.0 * plotter.pen);
    for stroke in strokes::uncovered(joined, COVERED * plotter.pen, NEAR * plotter.pen) {
        layers[stroke.pen as usize][1].push(strokes::fit(&stroke, plotter.tolerance()));
    }
    let mut stats = PlotStats::default();
    let mut at = Point::default();
    for layer in &mut layers {
        stats.pens += u32::from(layer.iter().any(|paths| !paths.is_empty()));
        for paths in layer {
            stats.add(strokes::order(paths, &mut at));
        }
    }
    let svg = write(
        &layers,
        &pens.colors,
        [plotter.width, height],
        plotter,
        precision,
    );
    (svg, stats)
}

/// Una linea da disegnare senza alzare la penna.
pub struct Path {
    curve: Curve,
    closed: bool,
}

impl Path {
    fn straight(stroke: &Stroke) -> Self {
        let points = stroke.points.iter().skip(1);
        Self {
            curve: Curve {
                start: stroke.points[0],
                segments: points.map(|&p| Segment::Line(p)).collect(),
            },
            closed: false,
        }
    }
}

impl PlotStats {
    fn add(&mut self, other: Self) {
        self.drawn += other.drawn;
        self.travel += other.travel;
        self.strokes += other.strokes;
        self.segments += other.segments;
    }
}

fn write(
    layers: &[[Vec<Path>; 2]],
    colors: &[[u8; 4]],
    [width, height]: [f64; 2],
    plotter: &Plotter,
    precision: u8,
) -> String {
    // Un centesimo di millimetro è già più fine di qualsiasi plotter.
    let digits = usize::from(precision.max(2));
    let unit = 10f64.powi(digits as i32);
    let units = |p: Point| [p.x, p.y].map(|v| (v * unit).round() as i64);
    let number = |v: f64| (v * unit).round() / unit;
    let (width, height) = (number(width), number(height));
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" width=\"{width}mm\" height=\"{height}mm\" viewBox=\"0 0 {width} {height}\">\n"
    );
    for (i, (layer, [r, g, b, _])) in layers.iter().zip(colors).enumerate() {
        if layer.iter().all(Vec::is_empty) {
            continue;
        }
        let name = i + 1;
        let _ = writeln!(
            out,
            "<g id=\"penna-{name}\" inkscape:groupmode=\"layer\" inkscape:label=\"{name} #{r:02x}{g:02x}{b:02x}\" fill=\"none\" stroke=\"#{r:02x}{g:02x}{b:02x}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">",
            number(plotter.pen)
        );
        for (paths, part) in layer.iter().zip(["retino", "linee"]) {
            if paths.is_empty() {
                continue;
            }
            let _ = writeln!(out, "<g id=\"penna-{name}-{part}\">");
            for path in paths {
                out.push_str("<path d=\"");
                let mut pen = Pen::new(&mut out, digits);
                pen.start(units(path.curve.start));
                for segment in &path.curve.segments {
                    match *segment {
                        Segment::Cubic(a, b, p) => pen.cubic([a, b, p].map(units)),
                        _ => pen.line(units(segment.end())),
                    }
                }
                if path.closed {
                    pen.close();
                }
                out.push_str("\"/>\n");
            }
            out.push_str("</g>\n");
        }
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    out
}

#[cfg(test)]
mod tests;
