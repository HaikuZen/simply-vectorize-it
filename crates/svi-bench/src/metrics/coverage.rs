//! Fessure: punti in cui il risultato lascia vedere lo sfondo sotto un'area che
//! nel riferimento è opaca.

use crate::raster::Raster;

/// Campioni per pixel nella misura geometrica.
pub const SCALE: usize = 4;

/// Campioni opachi del riferimento, esclusi quelli entro `radius` da un'area
/// non opaca: un bordo esterno spostato non è una fessura.
pub fn solid_mask(raster: &Raster, radius: usize) -> Vec<bool> {
    let (w, h) = (raster.width, raster.height);
    let open: Vec<bool> = raster.pixels().iter().map(|p| p[3] < 255).collect();
    if !open.contains(&true) {
        return vec![true; w * h];
    }
    // Dilatazione quadrata separabile delle aree non opache.
    let mut rows = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let line = &open[y * w..(y + 1) * w];
            rows[y * w + x] =
                line[x.saturating_sub(radius)..(x + radius + 1).min(w)].contains(&true);
        }
    }
    (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            !(y.saturating_sub(radius)..(y + radius + 1).min(h)).any(|y| rows[y * w + x])
        })
        .collect()
}

/// Alfa mancante sommata sull'area da coprire, in campioni. `None` se il
/// riferimento non ha aree opache.
pub fn deficit(solid: &[bool], result: &Raster) -> Option<f64> {
    let sum = solid
        .iter()
        .zip(result.pixels())
        .filter(|(solid, _)| **solid)
        .map(|(_, p)| f64::from(255 - p[3]) / 255.0)
        .sum();
    solid.contains(&true).then_some(sum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raster::Vector;

    fn measure(body: &str) -> (f64, f64) {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">{body}</svg>"#
        );
        let vector = Vector::parse(&svg).unwrap();
        let solid = |n: usize| vec![true; n];
        let fine = vector.render(40 * SCALE, 40 * SCALE, false, false).unwrap();
        let smooth = vector.render(40, 40, true, false).unwrap();
        (
            deficit(&solid(fine.width * fine.height), &fine).unwrap() / (SCALE * SCALE) as f64,
            deficit(&solid(1600), &smooth).unwrap(),
        )
    }

    #[test]
    fn separates_real_gaps_from_antialiasing_seams() {
        // Una fessura larga mezzo pixel e alta 40.
        let gap = r#"<path d="M0 0H20V40H0Z"/><path d="M20.5 0H40V40H20.5Z"/>"#;
        let (area, visible) = measure(gap);
        assert!((area - 20.0).abs() < 1e-9 && (visible - 20.0).abs() < 0.5);
        // Triangoli con il lato in comune: nessuna fessura geometrica, ma la
        // giunzione traspare quando ogni forma è sfumata per conto suo.
        let (area, visible) = measure(r#"<path d="M0 0H40L0 40Z"/><path d="M40 0V40H0Z"/>"#);
        assert_eq!(area, 0.0);
        assert!(visible > 5.0);
    }

    #[test]
    fn outer_edges_are_not_gaps() {
        let mut raster = Raster {
            width: 9,
            height: 9,
            data: vec![255; 9 * 9 * 4],
        };
        raster.data[4 * (4 * 9 + 4) + 3] = 0;
        let mask = solid_mask(&raster, 1);
        assert_eq!(mask.iter().filter(|&&m| !m).count(), 9);
    }
}
