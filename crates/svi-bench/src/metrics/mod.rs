//! Metriche di qualità. Le definizioni complete sono in `bench/README.md`.

pub mod banding;
pub mod color;
pub mod contour;
pub mod coverage;
pub mod nodes;
pub mod plot;
pub mod ssim;

/// Salto minimo tra pixel vicini (su 255) perché ci sia un contorno visibile.
pub const EDGE_STEP: u8 = 8;

pub fn mean(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

/// Percentile con il metodo del rango più vicino. Riordina `values`.
pub fn percentile(values: &mut [f64], p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let rank = ((values.len() as f64 * p).ceil() as usize).clamp(1, values.len());
    let (_, value, _) = values.select_nth_unstable_by(rank - 1, f64::total_cmp);
    Some(*value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_uses_nearest_rank() {
        let mut v: Vec<f64> = (1..=100).rev().map(f64::from).collect();
        assert_eq!(percentile(&mut v, 0.95), Some(95.0));
        assert_eq!(percentile(&mut [3.0], 0.95), Some(3.0));
        assert_eq!(percentile(&mut [], 0.95), None);
    }
}
