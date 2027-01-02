//! Spazio colore percettivo OKLab (Björn Ottosson, 2020).

use std::sync::LazyLock;

/// OKLab premoltiplicato per l'alfa, più l'alfa: la distanza euclidea tiene
/// conto della trasparenza e tutti i colori invisibili coincidono.
pub type Perceptual = [f32; 4];

/// Luce emessa per ogni valore di un canale.
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|c| {
        let c = c as f32 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
});

pub fn perceptual(rgba: [u8; 4]) -> Perceptual {
    let table = &*LINEAR;
    let linear = |c: u8| table[usize::from(c)];
    let [r, g, b] = [linear(rgba[0]), linear(rgba[1]), linear(rgba[2])];
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let alpha = f32::from(rgba[3]) / 255.0;
    [
        (0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s) * alpha,
        (1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s) * alpha,
        (0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s) * alpha,
        alpha,
    ]
}

/// Riduce le differenze tra i colori scuri, che `OKLab` esagera: due neri quasi
/// uguali vi distano quanto due grigi ben distinti. La chiarezza segue la
/// correzione proposta da Ottosson (2021), simile a quella di CIELAB; la tinta
/// si riduce in proporzione. Bianco e nero restano dove sono.
pub fn even_darks([l, a, b, alpha]: Perceptual) -> Perceptual {
    const K1: f32 = 0.206;
    const K2: f32 = 0.03;
    const K3: f32 = (1.0 + K1) / (1.0 + K2);
    if l <= 0.0 {
        return [l, a, b, alpha];
    }
    let t = K3 * l - K1;
    let scale = 0.5 * (t + (t * t + 4.0 * K2 * K3 * l).sqrt()) / l;
    [l * scale, a * scale, b * scale, alpha]
}

pub fn distance_sq(a: &Perceptual, b: &Perceptual) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_colors_are_not_overrated() {
        let gap = |a: u8, b: u8, f: fn(Perceptual) -> Perceptual| {
            let [a, b] = [a, b].map(|v| f(perceptual([v, v, v, 255])));
            distance_sq(&a, &b).sqrt()
        };
        // Due neri quasi uguali contano meno di due grigi ben distinti.
        assert!(gap(0, 14, |c| c) > gap(120, 160, |c| c));
        assert!(gap(0, 14, even_darks) < 0.5 * gap(120, 160, even_darks));
        assert!((gap(0, 255, even_darks) - 1.0).abs() < 1e-3);
    }
}
