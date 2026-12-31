//! Conteggio di nodi e tracciati, con la stessa regola per ogni motore.

use resvg::tiny_skia::{PathSegment, Point};
use resvg::usvg::{Group, Node, Tree};

/// Restituisce (nodi, tracciati).
///
/// La geometria è quella normalizzata da usvg, quindi primitive e tracciati
/// equivalenti pesano allo stesso modo. In un sottotracciato chiuso i nodi sono
/// pari ai segmenti, compreso quello di chiusura; in uno aperto uno in più.
pub fn count(tree: &Tree) -> (usize, usize) {
    fn visit(group: &Group, total: &mut (usize, usize)) {
        for node in group.children() {
            match node {
                Node::Group(group) => visit(group, total),
                Node::Path(path) => {
                    total.0 += path_nodes(path.data().segments());
                    total.1 += 1;
                }
                _ => {}
            }
        }
    }
    let mut total = (0, 0);
    visit(tree.root(), &mut total);
    total
}

fn path_nodes(segments: impl Iterator<Item = PathSegment>) -> usize {
    let near = |a: Point, b: Point| (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4;
    let (mut nodes, mut open) = (0, 0);
    let (mut start, mut last) = (Point::zero(), Point::zero());
    let line_to = |to: Point, last: &mut Point, open: &mut usize, curve: bool| {
        if curve || !near(*last, to) {
            *open += 1;
        }
        *last = to;
    };
    // Un sottotracciato aperto conta anche il punto iniziale.
    let finish_open = |open: usize| if open > 0 { open + 1 } else { 0 };
    for segment in segments {
        match segment {
            PathSegment::MoveTo(p) => {
                nodes += finish_open(open);
                open = 0;
                (start, last) = (p, p);
            }
            PathSegment::LineTo(p) => line_to(p, &mut last, &mut open, false),
            PathSegment::QuadTo(_, p) | PathSegment::CubicTo(_, _, p) => {
                line_to(p, &mut last, &mut open, true);
            }
            PathSegment::Close => {
                if open > 0 && !near(last, start) {
                    open += 1;
                }
                nodes += open;
                open = 0;
                last = start;
            }
        }
    }
    nodes + finish_open(open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes(body: &str) -> (usize, usize) {
        let svg =
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">{body}</svg>"#);
        count(&Tree::from_str(&svg, &Default::default(), &Default::default()).unwrap())
    }

    #[test]
    fn equivalent_shapes_count_the_same() {
        for body in [
            r#"<rect width="4" height="4"/>"#,
            r#"<path d="M0 0H4V4H0Z"/>"#,
            r#"<path d="M0 0H4V4H0V0Z"/>"#,
            r#"<path d="M0 0h4v4h-4z"/>"#,
        ] {
            assert_eq!(nodes(body), (4, 1), "{body}");
        }
        assert_eq!(nodes(r#"<path d="M0 0L4 4" stroke="red"/>"#), (2, 1));
        assert_eq!(nodes(r#"<path d="M0 0H4V4ZM5 5H8V8Z"/>"#), (6, 1));
        assert_eq!(nodes(r#"<circle cx="4" cy="4" r="3"/>"#), (4, 1));
    }
}
