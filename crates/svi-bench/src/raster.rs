//! Rasterizzazione di SVG con resvg.

use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{Options, ShapeRendering, Tree};

use crate::Result;

/// Pixel RGBA **premoltiplicati**.
#[derive(Clone)]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

/// SVG analizzato una sola volta, con e senza anti-aliasing.
pub struct Vector {
    smooth: Tree,
    crisp: Tree,
}

impl Vector {
    pub fn parse(svg: &str) -> Result<Self> {
        let parse = |shape_rendering| {
            let options = Options {
                shape_rendering,
                ..Options::default()
            };
            Tree::from_str(svg, &options, &Default::default())
        };
        Ok(Self {
            smooth: parse(ShapeRendering::GeometricPrecision)?,
            crisp: parse(ShapeRendering::CrispEdges)?,
        })
    }

    pub fn tree(&self) -> &Tree {
        &self.smooth
    }

    /// Rasterizza adattando il documento a `width`×`height`. Se `on_white`, lo
    /// sfondo è bianco opaco; altrimenti resta trasparente.
    pub fn render(
        &self,
        width: usize,
        height: usize,
        antialias: bool,
        on_white: bool,
    ) -> Result<Raster> {
        let mut pixmap = Pixmap::new(u32::try_from(width)?, u32::try_from(height)?)
            .ok_or("dimensioni del raster non valide")?;
        if on_white {
            pixmap.fill(Color::WHITE);
        }
        let tree = if antialias { &self.smooth } else { &self.crisp };
        let size = tree.size();
        let transform =
            Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
        resvg::render(tree, transform, &mut pixmap.as_mut());
        Ok(Raster {
            width,
            height,
            data: pixmap.take(),
        })
    }
}

impl Raster {
    pub fn from_straight(width: usize, height: usize, rgba: &[u8]) -> Self {
        let data = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let mul = |c: u8| ((u32::from(c) * u32::from(p[3]) + 127) / 255) as u8;
                [mul(p[0]), mul(p[1]), mul(p[2]), p[3]]
            })
            .collect();
        Self {
            width,
            height,
            data,
        }
    }

    pub fn to_straight(&self) -> Vec<u8> {
        self.pixels()
            .iter()
            .flat_map(|p| {
                let a = u32::from(p[3]);
                let div = |c: u8| {
                    (u32::from(c) * 255 + a / 2)
                        .checked_div(a)
                        .unwrap_or(0)
                        .min(255) as u8
                };
                [div(p[0]), div(p[1]), div(p[2]), p[3]]
            })
            .collect()
    }

    pub fn pixels(&self) -> &[[u8; 4]] {
        self.data.as_chunks().0
    }

    pub fn is_opaque(&self) -> bool {
        self.pixels().iter().all(|p| p[3] == 255)
    }

    /// Compone su uno sfondo grigio uniforme e restituisce solo RGB.
    pub fn over(&self, background: u8) -> Vec<[u8; 3]> {
        self.pixels()
            .iter()
            .map(|p| {
                let rest = (u32::from(background) * (255 - u32::from(p[3])) + 127) / 255;
                [p[0], p[1], p[2]].map(|c| (u32::from(c) + rest).min(255) as u8)
            })
            .collect()
    }

    /// Massima differenza tra i canali di due pixel.
    pub fn step(&self, a: usize, b: usize) -> u8 {
        (0..4)
            .map(|c| self.data[a * 4 + c].abs_diff(self.data[b * 4 + c]))
            .max()
            .unwrap_or(0)
    }
}
