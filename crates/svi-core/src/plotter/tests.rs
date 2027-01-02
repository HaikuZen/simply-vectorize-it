use super::{Hatch, PlotStats, Plotter};
use crate::path::absolute;
use crate::{Edits, Error, Limits, Options, RgbaImage, Segmentation};

const WHITE: [u8; 4] = [255; 4];
const BLACK: [u8; 4] = [20, 20, 24, 255];
const RED: [u8; 4] = [200, 30, 40, 255];

/// Quattro pixel per millimetro: 50 mm di lato.
const SIDE: u32 = 200;
const MM: f64 = 4.0;

fn plotter() -> Plotter {
    Plotter {
        width: f64::from(SIDE) / MM,
        ..Plotter::default()
    }
}

/// Immagine con i colori presi al centro dei pixel, in millimetri.
fn image(f: impl Fn(f64, f64) -> [u8; 4]) -> RgbaImage {
    let data = (0..SIDE)
        .flat_map(|y| (0..SIDE).map(move |x| (x, y)))
        .flat_map(|(x, y)| f((f64::from(x) + 0.5) / MM, (f64::from(y) + 0.5) / MM))
        .collect();
    RgbaImage::new(SIDE, SIDE, data, &Limits::default()).unwrap()
}

fn draw(image: &RgbaImage, plotter: Plotter) -> (String, PlotStats) {
    let options = Options {
        plotter: Some(plotter),
        ..Options::default()
    };
    let segmentation = Segmentation::new(image, &options).unwrap();
    let drawing = segmentation.draw(&Edits::default(), &options).unwrap();
    (drawing.svg, drawing.plot.unwrap())
}

/// Estremi dei segmenti di ogni linea del gruppo `part`.
fn lines(svg: &str, part: &str) -> Vec<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in absolute(svg).lines() {
        if line.starts_with("<g id") {
            inside = line.contains(part);
        }
        if let (true, Some(rest)) = (inside, line.strip_prefix("<path d=\"")) {
            let data = rest.split('"').next().unwrap();
            let mut points = Vec::new();
            for command in data.split_inclusive(['M', 'L', 'C', 'Z']).skip(1) {
                let values: Vec<f64> = command
                    .trim_end_matches(char::is_alphabetic)
                    .split([' ', ','])
                    .filter_map(|v| v.parse().ok())
                    .collect();
                if let [.., x, y] = values[..] {
                    points.push([x, y]);
                }
            }
            if data.ends_with('Z') {
                points.push(points[0]);
            }
            out.push(points);
        }
    }
    out
}

fn inside(x: f64, y: f64, [x0, y0, x1, y1]: [f64; 4]) -> bool {
    (x0..x1).contains(&x) && (y0..y1).contains(&y)
}

#[test]
fn a_thin_line_is_drawn_once_along_its_middle() {
    let picture = image(|x, y| {
        if inside(x, y, [10.0, 20.0, 40.0, 21.0]) {
            BLACK
        } else {
            WHITE
        }
    });
    let (svg, stats) = draw(&picture, plotter());
    assert_eq!(
        (stats.strokes, stats.segments, stats.pens),
        (1, 1, 1),
        "{svg}"
    );
    let found = &lines(&svg, "linee")[0];
    for [x, y] in found {
        assert!((y - 20.5).abs() < 0.1, "{found:?}");
        // La punta della penna copre anche il capo.
        assert!(
            (x - 10.5).abs() < 0.3 || (x - 39.5).abs() < 0.3,
            "{found:?}"
        );
    }
}

#[test]
fn a_wide_line_is_its_outline() {
    let bar = [10.0, 20.0, 40.0, 24.0];
    let picture = image(|x, y| if inside(x, y, bar) { BLACK } else { WHITE });
    let (svg, stats) = draw(&picture, plotter());
    assert_eq!(
        (stats.strokes, stats.segments, stats.drawn),
        (1, 4, 68),
        "{svg}"
    );
    let wide = Plotter {
        max_line: 5.0,
        ..plotter()
    };
    assert_eq!(draw(&picture, wide).1.segments, 1);
    let outlines = Plotter {
        max_line: 0.0,
        ..plotter()
    };
    assert_eq!(draw(&picture, outlines).1.drawn, 68);
}

#[test]
fn the_width_is_judged_point_by_point() {
    // Un disco con il manico.
    let picture = image(|x, y| {
        let disc = (x - 15.0).hypot(y - 25.0) < 8.0;
        if disc || inside(x, y, [20.0, 24.6, 45.0, 25.4]) {
            RED
        } else {
            WHITE
        }
    });
    let (svg, stats) = draw(&picture, plotter());
    assert_eq!(stats.strokes, 2, "{svg}");
    let all = lines(&svg, "linee");
    let (ring, handle): (Vec<_>, Vec<_>) = all.iter().partition(|l| l[0] == l[l.len() - 1]);
    assert_eq!((ring.len(), handle.len()), (1, 1), "{svg}");
    // Il manico comincia dove finisce il disco, che resta chiuso.
    let start = handle[0].iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    assert!((start - 23.0).abs() < 0.5, "{start}");
    let widest = ring[0].iter().map(|p| p[0]).fold(0.0, f64::max);
    assert!(widest < 23.5, "{widest}");
}

#[test]
fn a_shared_border_is_drawn_once() {
    let picture = image(|x, y| {
        if inside(x, y, [10.0, 10.0, 25.0, 40.0]) {
            RED
        } else if inside(x, y, [25.0, 10.0, 40.0, 40.0]) {
            BLACK
        } else {
            WHITE
        }
    });
    let (svg, stats) = draw(&picture, plotter());
    assert_eq!((stats.drawn, stats.pens), (150, 2), "{svg}");
}

#[test]
fn crossing_lines_go_straight_on() {
    let picture = image(|x, y| {
        let (u, v) = (x - 25.0, y - 25.0);
        let near = (u - v).abs().min((u + v).abs()) < 0.7;
        if near && u.abs() < 15.0 { BLACK } else { WHITE }
    });
    let (svg, stats) = draw(&picture, plotter());
    assert_eq!(stats.strokes, 2, "{svg}");
    assert!((82..=86).contains(&stats.drawn), "{stats:?}");
}

#[test]
fn hatching_stays_inside_and_skips_holes() {
    let ring = |x: f64, y: f64| (6.0..18.0).contains(&(x - 25.0).hypot(y - 25.0));
    let picture = image(|x, y| if ring(x, y) { RED } else { WHITE });
    let hatched = |hatch| draw(&picture, Plotter { hatch, ..plotter() });
    let (plain, none) = hatched(Hatch::None);
    assert!(lines(&plain, "retino").is_empty());
    let (svg, some) = hatched(Hatch::Lines);
    let spans = lines(&svg, "retino");
    for pair in spans.iter().flat_map(|l| l.windows(2)) {
        for i in 0..=20 {
            let t = f64::from(i) / 20.0;
            let [x, y] = [0, 1].map(|k| pair[0][k] + (pair[1][k] - pair[0][k]) * t);
            let far = (x - 25.0).hypot(y - 25.0);
            assert!((6.1..17.9).contains(&far), "{far} {pair:?}");
        }
    }
    // Un passo di 1,5 mm copre l'area con una linea lunga quanto area / passo.
    let area = std::f64::consts::PI * (18f64.powi(2) - 6f64.powi(2));
    let length = (some.drawn - none.drawn) as f64;
    assert!((length / (area / 1.5) - 1.0).abs() < 0.15, "{length}");
    assert!(hatched(Hatch::Cross).1.drawn > some.drawn + some.drawn / 3);
}

#[test]
fn the_paper_has_no_pen() {
    let (svg, stats) = draw(&image(|_, _| WHITE), plotter());
    assert_eq!(stats, PlotStats::default());
    assert!(svg.ends_with("</svg>\n") && !svg.contains("<path"));
    // Nemmeno un foglio colorato, mentre una forma bianca lo ha.
    let cream = [240, 225, 190, 255];
    let picture = image(|x, y| {
        if inside(x, y, [10.0, 10.0, 30.0, 30.0]) {
            WHITE
        } else {
            cream
        }
    });
    let (svg, stats) = draw(&picture, plotter());
    assert_eq!((stats.pens, stats.drawn), (1, 80), "{svg}");
}

#[test]
fn the_file_is_in_millimetres_and_self_contained() {
    let picture = image(|x, y| match (x as u32 / 7 + y as u32 / 5) % 3 {
        0 => RED,
        1 => BLACK,
        _ => WHITE,
    });
    let cross = Plotter {
        hatch: Hatch::Cross,
        ..plotter()
    };
    let (svg, stats) = draw(&picture, cross);
    assert!(svg.contains("width=\"50mm\" height=\"50mm\" viewBox=\"0 0 50 50\""));
    assert!(!svg.contains("href") && !svg.contains("<script") && !svg.contains("fill=\"#"));
    assert_eq!(stats.pens, 2);
    assert_eq!(draw(&picture, cross), (svg, stats));
}

#[test]
fn wrong_measures_are_errors() {
    let picture = image(|_, _| WHITE);
    let default = Plotter::default;
    for plotter in [
        Plotter {
            width: 0.0,
            ..default()
        },
        Plotter {
            pen: f64::NAN,
            ..default()
        },
        Plotter {
            max_line: -1.0,
            ..default()
        },
        Plotter {
            hatch_step: 0.0,
            ..default()
        },
        Plotter {
            hatch_angle: f64::INFINITY,
            ..default()
        },
    ] {
        let options = Options {
            plotter: Some(plotter),
            ..Options::default()
        };
        assert!(matches!(
            Segmentation::new(&picture, &options),
            Err(Error::InvalidOption(_))
        ));
    }
}

#[test]
fn extreme_measures_and_tiny_images_do_not_panic() {
    let extreme = [
        Plotter {
            width: 2000.0,
            pen: 0.05,
            ..Plotter::default()
        },
        Plotter {
            width: 10.0,
            pen: 5.0,
            max_line: 50.0,
            ..Plotter::default()
        },
        Plotter {
            width: 10.0,
            pen: 0.05,
            max_line: 0.0,
            hatch_step: 0.1,
            ..Plotter::default()
        },
    ];
    for (w, h) in [(1, 1), (13, 3)] {
        let data = (0..w * h).flat_map(|i| [(i * 97 % 256) as u8, (i * 31 % 256) as u8, 0, 255]);
        let image = RgbaImage::new(w, h, data.collect(), &Limits::default()).unwrap();
        for plotter in extreme {
            draw(
                &image,
                Plotter {
                    hatch: Hatch::Cross,
                    ..plotter
                },
            );
        }
    }
}
