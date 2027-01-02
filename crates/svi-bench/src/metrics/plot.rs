//! Fedeltà di un disegno a sole linee, in millimetri.
//!
//! Il riferimento si ricava dall'SVG originale: la linea centrale dei tratti fino
//! alla larghezza massima, il contorno dei tratti più larghi e delle zone piene.
//! Un contorno coperto da un tratto sottile non conta, perché il tratto lo disegna
//! già.

use std::collections::BTreeMap;

use resvg::tiny_skia::{Path, PathSegment, Point, Stroke, Transform};
use resvg::usvg::{Group, Node, Paint, Tree};
use serde::{Deserialize, Serialize};

use crate::Result;
use crate::metrics::mean;
use crate::raster::{Raster, Vector};

/// Distanza tra due campioni, in millimetri.
const STEP: f64 = 0.1;
/// Oltre questa distanza una linea manca, o è di troppo: lo spessore della penna.
pub const FAR: f64 = 0.5;
/// Distanza massima misurata: oltre conta come tale.
const REACH: f64 = 5.0;
/// Pixel per millimetro con cui si riconosce lo sfondo.
const FINE: f64 = 5.0;

type Dot = [f64; 2];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlotQuality {
    /// Distanza media delle linee originali da quelle disegnate, in millimetri,
    /// e parte oltre lo spessore della penna.
    pub missing_mean: Option<f64>,
    pub missing_share: Option<f64>,
    /// Il contrario: linee disegnate che nell'originale non ci sono.
    pub spurious_mean: Option<f64>,
    pub spurious_share: Option<f64>,
    /// Lunghezza disegnata rispetto a quella originale.
    pub length_ratio: f64,
    /// Linee staccate e segmenti, nel disegno e nell'originale.
    pub strokes: f64,
    pub segments: f64,
    pub reference_strokes: f64,
    pub reference_segments: f64,
    /// Lunghezza del retino, in millimetri, e parte che cade sullo sfondo.
    pub hatch: Option<f64>,
    pub hatch_outside: Option<f64>,
}

impl PlotQuality {
    pub fn fields(&self) -> [(&'static str, Option<f64>); 9] {
        [
            ("plot_missing_mean", self.missing_mean),
            ("plot_missing_share", self.missing_share),
            ("plot_spurious_mean", self.spurious_mean),
            ("plot_spurious_share", self.spurious_share),
            ("plot_length_ratio", Some(self.length_ratio)),
            ("plot_strokes", Some(self.strokes)),
            ("plot_segments", Some(self.segments)),
            ("plot_hatch", self.hatch),
            ("plot_hatch_outside", self.hatch_outside),
        ]
    }
}

/// Linee campionate, una lista per ogni linea staccata.
#[derive(Default)]
struct Lines {
    strokes: Vec<Vec<Dot>>,
    segments: usize,
}

impl Lines {
    fn add(&mut self, path: &Path, scale: f64) {
        let dot = |p: Point| [f64::from(p.x) * scale, f64::from(p.y) * scale];
        let mut at = [0.0; 2];
        let mut start = at;
        for segment in path.segments() {
            let (curve, count) = match segment {
                PathSegment::MoveTo(p) => {
                    at = dot(p);
                    start = at;
                    self.strokes.push(vec![at]);
                    continue;
                }
                PathSegment::LineTo(p) => ([at, at, dot(p), dot(p)], 1),
                PathSegment::QuadTo(c, p) => {
                    let (c, p) = (dot(c), dot(p));
                    let mix = |a: Dot| [0, 1].map(|k| (a[k] + 2.0 * c[k]) / 3.0);
                    ([at, mix(at), mix(p), p], 1)
                }
                PathSegment::CubicTo(a, b, p) => ([at, dot(a), dot(b), dot(p)], 1),
                PathSegment::Close => ([at, at, start, start], usize::from(at != start)),
            };
            self.segments += count;
            let length: f64 = curve.windows(2).map(|p| gap(p[0], p[1])).sum();
            let n = ((length / STEP).ceil() as usize).max(1);
            let Some(stroke) = self.strokes.last_mut() else {
                continue;
            };
            for i in 1..=n {
                let t = i as f64 / n as f64;
                let u = 1.0 - t;
                let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                stroke.push([0, 1].map(|k| (0..4).map(|i| weights[i] * curve[i][k]).sum()));
            }
            at = curve[3];
        }
    }

    fn length(&self) -> f64 {
        let pairs = self.strokes.iter().flat_map(|s| s.windows(2));
        pairs.map(|p| gap(p[0], p[1])).sum()
    }

    /// Campioni a distanza regolare, così ogni tratto pesa quanto è lungo.
    fn dots(&self) -> Vec<Dot> {
        let mut out = Vec::new();
        for stroke in &self.strokes {
            out.push(stroke[0]);
            let mut left = STEP;
            for p in stroke.windows(2) {
                let length = gap(p[0], p[1]);
                while left < length {
                    let t = left / length;
                    out.push([0, 1].map(|k| p[0][k] + (p[1][k] - p[0][k]) * t));
                    left += STEP;
                }
                left -= length;
            }
        }
        out
    }
}

fn gap(a: Dot, b: Dot) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Campioni divisi in caselle di un millimetro.
struct Index(BTreeMap<[i64; 2], Vec<Dot>>);

impl Index {
    fn new(dots: &[Dot]) -> Self {
        let mut cells: BTreeMap<[i64; 2], Vec<Dot>> = BTreeMap::new();
        for &dot in dots {
            cells
                .entry(dot.map(|v| v.floor() as i64))
                .or_default()
                .push(dot);
        }
        Self(cells)
    }

    fn distance(&self, dot: Dot) -> f64 {
        let [x, y] = dot.map(|v| v.floor() as i64);
        let mut best = REACH;
        for ring in 0..=REACH as i64 {
            if best <= (ring - 1) as f64 {
                break;
            }
            for j in -ring..=ring {
                for i in -ring..=ring {
                    if i.abs().max(j.abs()) == ring
                        && let Some(dots) = self.0.get(&[x + i, y + j])
                    {
                        best = dots.iter().fold(best, |best, &d| best.min(gap(d, dot)));
                    }
                }
            }
        }
        best
    }
}

/// Distanza media e parte oltre [`FAR`].
fn compare(from: &[Dot], to: &[Dot]) -> [Option<f64>; 2] {
    let index = Index::new(to);
    let gaps: Vec<f64> = from.iter().map(|&d| index.distance(d)).collect();
    let far: Vec<f64> = gaps.iter().map(|&g| f64::from(g > FAR)).collect();
    [mean(&gaps), mean(&far)]
}

fn visit<'a>(group: &'a Group, f: &mut impl FnMut(&'a resvg::usvg::Path, bool), hatch: bool) {
    let hatch = hatch || group.id().ends_with("-retino");
    for node in group.children() {
        match node {
            Node::Group(group) => visit(group, f, hatch),
            Node::Path(path) => f(path, hatch),
            _ => {}
        }
    }
}

/// Riferimento di un disegno.
pub struct Reference {
    lines: Lines,
    dots: Vec<Dot>,
    length: f64,
    segments: usize,
    paper: Raster,
    width_mm: f64,
}

impl Reference {
    /// `max_line` è la larghezza massima di una linea sola.
    pub fn new(vector: &Vector, width_mm: f64, max_line: f64) -> Result<Self> {
        let tree = vector.tree();
        let scale = width_mm / f64::from(tree.size().width());
        let mut lines = Lines::default();
        let mut thin: Vec<(Lines, f64)> = Vec::new();
        let mut borders = Lines::default();
        visit(
            tree.root(),
            &mut |path, _| {
                let Some(data) = drawn(path, tree) else {
                    return;
                };
                if path.fill().is_some() {
                    borders.add(&data, scale);
                }
                let Some(stroke) = path.stroke() else {
                    return;
                };
                let width = f64::from(stroke.width().get()) * scale;
                let white = matches!(stroke.paint(), Paint::Color(c) if c.red.min(c.green).min(c.blue) == 255);
                if width <= max_line && !white {
                    lines.add(&data, scale);
                    let mut single = Lines::default();
                    single.add(&data, scale);
                    thin.push((single, width));
                } else if let Some(outline) = outline(&data, stroke) {
                    borders.add(&outline, scale);
                }
            },
            false,
        );
        // Un contorno sotto un tratto sottile è già disegnato dal tratto.
        let covers: Vec<(Index, f64)> = thin
            .iter()
            .map(|(lines, width)| (Index::new(&lines.dots()), width / 2.0 + STEP))
            .collect();
        let hidden = |dot: Dot| covers.iter().any(|(index, w)| index.distance(dot) <= *w);
        let mut dots = lines.dots();
        let mut length = lines.length();
        let all = borders.dots();
        let seen: Vec<Dot> = all.iter().copied().filter(|&d| !hidden(d)).collect();
        length += borders.length() * seen.len() as f64 / all.len().max(1) as f64;
        // I segmenti nascosti non si contano, in proporzione.
        let segments = lines.segments
            + (borders.segments as f64 * seen.len() as f64 / all.len().max(1) as f64).round()
                as usize;
        if seen.len() * 2 > all.len() {
            lines.strokes.append(&mut borders.strokes);
        }
        dots.extend(seen);
        let side = (width_mm * FINE) as usize;
        let ratio = f64::from(tree.size().height() / tree.size().width());
        let paper = vector.render(side, (side as f64 * ratio) as usize, false, true)?;
        Ok(Self {
            lines,
            dots,
            length,
            segments,
            paper,
            width_mm,
        })
    }

    /// Misura un SVG. Le forme piene valgono come linee lungo il loro contorno.
    pub fn measure(&self, svg: &str) -> Result<PlotQuality> {
        let vector = Vector::parse(svg)?;
        let tree = vector.tree();
        let scale = self.width_mm / f64::from(tree.size().width());
        let (mut lines, mut hatch) = (Lines::default(), Lines::default());
        visit(
            tree.root(),
            &mut |path, hatched| {
                if let Some(data) = drawn(path, tree) {
                    if hatched { &mut hatch } else { &mut lines }.add(&data, scale);
                }
            },
            false,
        );
        let dots = lines.dots();
        let [missing_mean, missing_share] = compare(&self.dots, &dots);
        let [spurious_mean, spurious_share] = compare(&dots, &self.dots);
        let filled = hatch.dots();
        let outside: Vec<f64> = filled
            .iter()
            .map(|&d| f64::from(self.is_paper(d)))
            .collect();
        Ok(PlotQuality {
            missing_mean,
            missing_share,
            spurious_mean,
            spurious_share,
            length_ratio: lines.length() / self.length.max(1e-9),
            strokes: lines.strokes.len() as f64,
            segments: lines.segments as f64,
            reference_strokes: self.lines.strokes.len() as f64,
            reference_segments: self.segments as f64,
            hatch: (!filled.is_empty()).then(|| hatch.length()),
            hatch_outside: mean(&outside),
        })
    }

    fn is_paper(&self, dot: Dot) -> bool {
        let [x, y] = dot.map(|v| (v * FINE).max(0.0) as usize);
        let (w, h) = (self.paper.width, self.paper.height);
        x >= w || y >= h || self.paper.pixels()[y * w + x] == [255; 4]
    }
}

/// Geometria di un tracciato, tranne quella dello sfondo.
fn drawn(path: &resvg::usvg::Path, tree: &Tree) -> Option<Path> {
    let data = path
        .data()
        .clone()
        .transform(path.abs_transform() as Transform)?;
    let (b, size) = (data.bounds(), tree.size());
    let whole = path.fill().is_some()
        && b.left() <= 0.01
        && b.top() <= 0.01
        && b.right() >= size.width() - 0.01
        && b.bottom() >= size.height() - 0.01;
    if !whole {
        return Some(data);
    }
    // Dello sfondo di una mappa planare restano i fori, che sono bordi veri, ma
    // ogni foro ripete il contorno della forma che lo riempie.
    None
}

fn outline(data: &Path, stroke: &resvg::usvg::Stroke) -> Option<Path> {
    let stroke = Stroke {
        width: stroke.width().get(),
        line_cap: match stroke.linecap() {
            resvg::usvg::LineCap::Butt => resvg::tiny_skia::LineCap::Butt,
            resvg::usvg::LineCap::Round => resvg::tiny_skia::LineCap::Round,
            resvg::usvg::LineCap::Square => resvg::tiny_skia::LineCap::Square,
        },
        line_join: resvg::tiny_skia::LineJoin::Round,
        ..Stroke::default()
    };
    data.stroke(&stroke, 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg(body: &str) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" width="100" height="100"><rect width="100" height="100" fill="#fff"/>{body}</svg>"##
        )
    }

    fn measure(original: &str, result: &str) -> PlotQuality {
        let vector = Vector::parse(&svg(original)).unwrap();
        let reference = Reference::new(&vector, 100.0, 1.5).unwrap();
        reference.measure(&svg(result)).unwrap()
    }

    #[test]
    fn a_shifted_line_is_measured() {
        let line = |y: f64| {
            format!(r##"<path fill="none" stroke="#000" stroke-width="1" d="M10 {y}H90"/>"##)
        };
        let same = measure(&line(50.0), &line(50.0));
        assert!(same.missing_mean.unwrap() < 1e-6 && (same.length_ratio - 1.0).abs() < 1e-6);
        let moved = measure(&line(50.0), &line(50.3));
        assert!((moved.missing_mean.unwrap() - 0.3).abs() < 0.01);
        assert_eq!(moved.missing_share, Some(0.0));
        let far = measure(&line(50.0), &line(52.0));
        assert_eq!(far.spurious_share, Some(1.0));
    }

    #[test]
    fn a_wide_line_is_its_outline_and_covered_borders_do_not_count() {
        let wide = r##"<path fill="none" stroke="#000" stroke-width="4" d="M10 50H90"/>"##;
        let sides = r##"<path fill="none" stroke="#000" d="M10 48H90M10 52H90"/>"##;
        let found = measure(wide, sides);
        assert!(found.missing_mean.unwrap() < 0.1, "{found:?}");
        let shape = r##"<rect x="20" y="20" width="40" height="40" fill="#c00" stroke="#000"/>"##;
        let line = r##"<rect x="20" y="20" width="40" height="40" fill="none" stroke="#000"/>"##;
        let found = measure(shape, line);
        assert!((found.length_ratio - 1.0).abs() < 0.01, "{found:?}");
    }

    #[test]
    fn hatching_outside_the_shape_is_found() {
        let shape = r##"<rect x="20" y="20" width="40" height="40" fill="#c00"/>"##;
        let hatch =
            r##"<g id="penna-1-retino"><path fill="none" stroke="#c00" d="M20 30H100"/></g>"##;
        let found = measure(shape, hatch);
        assert!(
            (found.hatch_outside.unwrap() - 0.5).abs() < 0.01,
            "{found:?}"
        );
        assert!((found.hatch.unwrap() - 80.0).abs() < 1e-6);
    }
}
