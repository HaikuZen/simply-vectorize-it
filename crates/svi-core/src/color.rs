//! Spazio colore percettivo OKLab (Björn Ottosson, 2020).

/// OKLab premoltiplicato per l'alfa, più l'alfa: la distanza euclidea tiene
/// conto della trasparenza e tutti i colori invisibili coincidono.
pub type Perceptual = [f32; 4];

pub fn perceptual(rgba: [u8; 4]) -> Perceptual {
    let linear = |c: u8| {
        let c = f32::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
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

pub fn distance_sq(a: &Perceptual, b: &Perceptual) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum()
}
