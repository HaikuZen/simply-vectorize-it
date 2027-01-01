//! Posizione dei confini con precisione inferiore al pixel.
//!
//! La copertura di un pixel misto dice quanta parte appartiene alle due
//! regioni. Sommandola lungo una riga che attraversa il confine si ottiene la
//! posizione media del bordo in quella riga, esatta per un bordo dritto.
//! Dove non ci sono pixel misti resta il punto medio del lato del reticolo.

use std::borrow::Cow;

use crate::denoise::weigh;
use crate::fit::{Point, point};
use crate::mixture::{Blend, blend, coverage, distance, leaking};
use crate::regions::Regions;
use crate::topology::{Chain, Vertex};

/// Scarto tipico di un punto medio del reticolo da un bordo dritto: `1/√12`, con
/// un po' di margine.
const CRISP_NOISE: f64 = 0.33;
/// Scarto tipico della posizione ricavata dalla copertura.
const SMOOTH_NOISE: f64 = 0.08;
/// Come sopra, in un'immagine con artefatti JPEG.
const NOISY_FLOOR: f64 = 0.12;
/// Quanto gli artefatti allargano le soglie `RESIDUAL` e `PURE`.
const NOISE_RESIDUAL: f32 = 20.0;
const NOISE_PURE: f32 = 3.0;
/// Pesi di luminosità e tinta in un'immagine con artefatti JPEG. La tinta vi è
/// conservata a metà risoluzione: ai bordi sposterebbe la posizione, quindi serve
/// solo tra colori ugualmente chiari.
const LIGHT: f32 = 1.386;
const TINT: f32 = 0.139;
/// Coperture fuori da questo intervallo si considerano piene o nulle.
const PURE: f32 = 0.03;
/// Distanza massima di un colore dal segmento tra le due regioni.
const RESIDUAL: f32 = 0.08;
/// Peso di un pixel accanto a più forme, dove la quota coperta non si sa.
const CROWDED: f64 = 0.6;
/// Contrasto minimo per fidarsi della copertura dei soli lati.
const CLEAR: f32 = 0.05;
/// Pixel esaminati per lato alla ricerca di un colore puro.
const DEPTH: isize = 3;
/// Semplificando, tolleranza e rumore crescono di questa parte ovunque, e fino
/// a tanto di più dove il contrasto scende sotto `FAINT`.
const SLACK: f64 = 0.4;
const FAINT_SLACK: f64 = 2.0;
const FAINT: f64 = 0.2;
/// Colori dell'immagine provati come sfondo che traspare.
const MAX_UNDER: usize = 8;

/// Campioni del confine descritto da una catena.
pub struct Trace {
    pub points: Vec<Point>,
    /// Quali campioni vengono da un lato verticale del reticolo.
    pub upright: Vec<bool>,
    /// Scarto quadratico medio atteso rispetto al bordo vero.
    pub noise: f64,
    /// Quanto allargare la tolleranza, da 1 in su.
    pub slack: f64,
    /// Quanto preferire meno nodi a uno scarto minore, da 0 a 1.
    pub simplicity: f64,
    /// I campioni sono più precisi del pixel.
    pub smooth: bool,
}

pub struct Edges<'a> {
    /// Regioni di partenza, prima delle modifiche.
    regions: &'a Regions,
    pixels: Cow<'a, [Blend]>,
    /// Ampiezza degli artefatti JPEG.
    noise: f32,
    /// Da 0 a 1: quanto semplificare i confini, soprattutto quelli tenui.
    simplicity: f64,
    residual: f32,
    palette: Vec<Blend>,
    /// Colori che possono trasparire tra due forme: bianco, trasparente e
    /// quelli più estesi.
    under: Vec<Blend>,
}

/// Come si ricava la copertura dai colori lungo una catena.
#[derive(Clone, Copy)]
enum Model<'a> {
    Plain,
    /// Traspare un terzo colore; il secondo campo dice se la regione a sinistra
    /// sta sopra.
    Leak(&'a Blend, bool),
}

#[derive(Clone, Copy)]
struct Crossing {
    point: Point,
    /// Tocca un pixel misto.
    mixed: bool,
    /// Il confine attraversa la riga senza correrle quasi parallelo, e i colori
    /// sono spiegati dalle due sole regioni.
    good: bool,
    vertical: bool,
}

impl<'a> Edges<'a> {
    pub fn new(pixels: &'a [Blend], palette: &[[u8; 4]], regions: &'a Regions, noise: f32) -> Self {
        let weigh = |c: Blend| {
            if noise > 0.0 {
                weigh(&c, LIGHT, TINT)
            } else {
                c
            }
        };
        let pixels = if noise > 0.0 {
            Cow::Owned(pixels.iter().map(|&c| weigh(c)).collect())
        } else {
            Cow::Borrowed(pixels)
        };
        let blend = |c: [u8; 4]| weigh(blend(c));
        let mut areas = vec![0u64; palette.len()];
        for (&color, &area) in regions.colors.iter().zip(&regions.areas).skip(1) {
            areas[usize::from(color)] += u64::from(area);
        }
        let mut order: Vec<usize> = (0..palette.len()).collect();
        order.sort_by_key(|&i| (std::cmp::Reverse(areas[i]), i));
        let under = [[255; 4], [0; 4]]
            .into_iter()
            .chain(order.into_iter().take(MAX_UNDER).map(|i| palette[i]))
            .map(blend)
            .collect();
        Self {
            under,
            regions,
            pixels,
            noise,
            simplicity: 0.0,
            residual: RESIDUAL.max(noise * NOISE_RESIDUAL),
            palette: palette.iter().map(|&c| blend(c)).collect(),
        }
    }

    pub fn simplified(mut self, simplicity: f64) -> Self {
        self.simplicity = simplicity;
        self
    }

    /// Un confine tra colori simili può scostarsi di più: l'occhio non lo nota.
    fn slack(&self, contrast: f32) -> f64 {
        let faint = (1.0 - f64::from(contrast) / FAINT).max(0.0);
        1.0 + self.simplicity * FAINT_SLACK * faint
    }

    pub fn trace(&self, chain: &Chain) -> Trace {
        let middles = || {
            chain
                .points
                .windows(2)
                .map(|p| middle(p[0], p[1]))
                .collect::<Vec<Point>>()
        };
        // Una catena tra regioni unite costeggia più coppie di quelle di
        // partenza, e ogni tratto ha i suoi colori.
        let sides: Vec<&[Vertex]> = chain.points.windows(2).collect();
        let mut contrast = f32::INFINITY;
        let mut strongest = 0f32;
        let mut crossings: Vec<Crossing> = Vec::with_capacity(sides.len());
        for run in sides.chunk_by(|p, q| self.pair(p) == self.pair(q)) {
            let (left, right) = self.pair(run[0]);
            let difference = distance(self.color(left), self.color(right));
            contrast = contrast.min(difference);
            strongest = strongest.max(difference);
            let model = self.model(run, left, right);
            crossings.extend(run.iter().map(|p| self.crossing(p[0], p[1], left, model)));
        }
        let slack = self.slack(strongest);
        if !is_smooth(&crossings, contrast) {
            return Trace {
                points: middles(),
                upright: crossings.iter().map(|c| c.vertical).collect(),
                noise: CRISP_NOISE * slack,
                slack: slack * (1.0 + SLACK * self.simplicity),
                simplicity: self.simplicity,
                smooth: false,
            };
        }
        // I lati quasi paralleli al bordo ripetono peggio ciò che dicono gli
        // altri: servono solo dove mancano.
        let n = crossings.len();
        let kept: Vec<&Crossing> = (0..n)
            .filter(|&i| {
                crossings[i].good
                    || !(i.saturating_sub(2)..(i + 3).min(n)).any(|j| crossings[j].good)
            })
            .map(|i| &crossings[i])
            .collect();
        let upright = kept.iter().map(|c| c.vertical).collect();
        let points: Vec<Point> = kept.iter().map(|c| c.point).collect();
        let points = if self.noise > 0.0 {
            relax(&points, chain.ends.is_none())
        } else {
            points
        };
        // Con poco contrasto i 256 livelli limitano la precisione.
        let contrast = f64::from(contrast);
        let error = 0.4 / 255.0 + f64::from(self.noise) * 2.0;
        let floor = if self.noise > 0.0 {
            NOISY_FLOOR
        } else {
            SMOOTH_NOISE
        };
        Trace {
            points,
            upright,
            noise: (error / contrast).clamp(floor, CRISP_NOISE) * slack,
            slack: slack * (1.0 + SLACK * self.simplicity),
            simplicity: self.simplicity,
            smooth: true,
        }
    }

    /// Immagine con artefatti JPEG o trame.
    pub fn noisy(&self) -> bool {
        self.noise > 0.0
    }

    /// Differenza di colore tra le regioni ai lati di un lato unitario.
    pub fn contrast(&self, side: &[Vertex]) -> f32 {
        let (left, right) = self.pair(side);
        distance(self.color(left), self.color(right))
    }

    pub fn area(&self, region: u32) -> u32 {
        self.regions.areas[region as usize]
    }

    /// Parte di un pixel coperta da `region`, circondata dal colore di `around`,
    /// e quanto fidarsene. `beside` riconosce le regioni che la circondano:
    /// accanto alle altre si sa solo a chi è stato assegnato il pixel.
    pub fn share(
        &self,
        x: i64,
        y: i64,
        region: u32,
        around: u32,
        beside: impl Fn(u32) -> bool,
    ) -> (f64, f64) {
        let (w, h) = (self.regions.width as i64, self.regions.height as i64);
        let label = |x: i64, y: i64| {
            (x >= 0 && y >= 0 && x < w && y < h).then(|| self.regions.labels[(y * w + x) as usize])
        };
        let Some(own) = label(x, y) else {
            return (0.0, 0.0);
        };
        let alone = (-1..2)
            .flat_map(|dy| (-1..2).map(move |dx| (x + dx, y + dy)))
            .filter_map(|(x, y)| label(x, y))
            .all(|l| l == region || beside(l));
        if !alone {
            return (f64::from(u8::from(own == region)), CROWDED);
        }
        let c = &self.pixels[(y * w + x) as usize];
        let (t, _) = coverage(c, self.color(region), self.color(around));
        (f64::from(t.clamp(0.0, 1.0)), 1.0)
    }

    pub fn color(&self, region: u32) -> &Blend {
        &self.palette[usize::from(self.regions.colors[region as usize])]
    }

    /// Celle ai due lati di un lato unitario interno all'immagine.
    fn cells(&self, from: Vertex, to: Vertex) -> [usize; 2] {
        let w = self.regions.width;
        let after = from.1.min(to.1) as usize * w + from.0.min(to.0) as usize;
        [if from.0 == to.0 { after - 1 } else { after - w }, after]
    }

    /// Regioni di partenza a sinistra e a destra di un lato unitario.
    fn pair(&self, side: &[Vertex]) -> (u32, u32) {
        let (from, to) = (side[0], side[1]);
        let [first, second] = self.cells(from, to).map(|i| self.regions.labels[i]);
        if to.0 > from.0 || to.1 < from.1 {
            (first, second)
        } else {
            (second, first)
        }
    }

    /// Prova a spiegare i pixel misti con i due colori soltanto; se non bastano,
    /// con un terzo che traspare.
    fn model(&self, sides: &[&[Vertex]], left: u32, right: u32) -> Model<'_> {
        let (a, b) = (self.color(left), self.color(right));
        let mixed: Vec<&Blend> = sides
            .iter()
            .flat_map(|p| self.cells(p[0], p[1]))
            .map(|i| &self.pixels[i])
            .filter(|c| {
                distance(c, a) > self.residual / 2.0 && distance(c, b) > self.residual / 2.0
            })
            .take(400)
            .collect();
        let score = |gap: &dyn Fn(&Blend) -> f32| {
            mixed.iter().map(|c| gap(c).min(0.2)).sum::<f32>() / mixed.len().max(1) as f32
        };
        let plain = score(&|c| coverage(c, a, b).1);
        let mut best = (plain * 0.5, Model::Plain);
        if plain > self.residual / 4.0 {
            for under in &self.under {
                for left_on_top in [false, true] {
                    let (low, top) = if left_on_top { (b, a) } else { (a, b) };
                    let gap = score(&|c| leaking(c, low, top, under).1);
                    if gap < best.0 {
                        best = (gap, Model::Leak(under, left_on_top));
                    }
                }
            }
        }
        best.1
    }

    fn crossing(&self, from: Vertex, to: Vertex, left: u32, model: Model) -> Crossing {
        let w = self.regions.width as isize;
        let vertical = from.0 == to.0;
        let (x, y) = (from.0.min(to.0) as isize, from.1.min(to.1) as isize);
        // Il lato separa la cella `p` da quella dopo, lungo l'asse.
        let (px, py, dx, dy) = if vertical {
            (x - 1, y, 1, 0)
        } else {
            (x, y - 1, 0, 1)
        };
        let h = self.regions.height as isize;
        let cell = |k: isize, across: isize| {
            let (x, y) = (px + k * dx + across * dy, py + k * dy + across * dx);
            (x >= 0 && y >= 0 && x < w && y < h).then(|| (y * w + x) as usize)
        };
        let middle = middle(from, to);
        let mut out = Crossing {
            point: middle,
            mixed: false,
            good: false,
            vertical,
        };
        let (Some(p), Some(q)) = (cell(0, 0), cell(1, 0)) else {
            return out;
        };
        let labels = &self.regions.labels;
        let color_of = |label: u32| self.regions.colors[label as usize];
        let (a, b) = (labels[p], labels[q]);
        let (ca, cb) = (
            &self.palette[usize::from(color_of(a))],
            &self.palette[usize::from(color_of(b))],
        );
        let level = self.noise * NOISE_PURE / distance(ca, cb).max(0.01);
        let pure = level.clamp(PURE, 0.2);
        let share = |i: usize| {
            let c = &self.pixels[i];
            let (t, gap) = match model {
                Model::Plain => coverage(c, ca, cb),
                Model::Leak(under, left_on_top) if left_on_top == (a == left) => {
                    let (t, gap) = leaking(c, cb, ca, under);
                    (1.0 - t, gap)
                }
                Model::Leak(under, _) => leaking(c, ca, cb, under),
            };
            let t = if t < pure {
                0.0
            } else if t > 1.0 - pure {
                1.0
            } else {
                t
            };
            (f64::from(t), gap)
        };
        let ((tp, gp), (tq, gq)) = (share(p), share(q));
        let full = |t: f64| t == 0.0 || t == 1.0;
        out.mixed = !full(tp) || !full(tq);

        // Verso l'interno di ciascuna regione, fino a un pixel puro.
        let side = |label: u32, first: isize, step: isize, full: f64| {
            // Somma, se la regione è più larga della sfumatura, se i colori
            // tornano.
            let (mut sum, mut fits) = (0.0, true);
            for n in 0..=DEPTH {
                let k = first + n * step;
                let Some(i) = cell(k, 0) else {
                    return (sum, true, fits);
                };
                if labels[i] != label {
                    return (sum, false, fits);
                }
                let (t, gap) = share(i);
                fits &= gap <= self.residual;
                sum += t - full;
                if t == full {
                    return (sum, true, fits);
                }
            }
            // Transizione molto larga, come in una sfumatura: la posizione
            // dipenderebbe da differenze di colore minime.
            (sum, true, false)
        };
        let (sum_a, thick_a, fits_a) = side(a, 0, -1, 1.0);
        let (sum_b, thick_b, fits_b) = side(b, 1, 1, 0.0);
        let shift = match (thick_a, thick_b) {
            (true, true) => Some(sum_a + sum_b),
            // Regione sottile: anche l'altro suo bordo toglie copertura, quindi
            // si usano larghezza e baricentro.
            (false, true) => strip(|k| {
                let i = cell(-k, 0)?;
                Some((
                    share(i).0,
                    labels[i] == a,
                    color_of(labels[i]) == color_of(b),
                ))
            })
            .map(|s| -s),
            (true, false) => strip(|k| {
                let i = cell(k + 1, 0)?;
                let same = color_of(labels[i]) == color_of(a);
                Some((1.0 - share(i).0, labels[i] == b, same))
            }),
            (false, false) => None,
        };
        let fits = fits_a && fits_b && shift.is_some();
        out.mixed &= fits;
        let shift = shift.filter(|_| fits).unwrap_or_else(|| {
            // Posizione in cui la copertura, interpolata, vale metà.
            let (tp, tq) = (tp.clamp(0.0, 1.0), tq.clamp(0.0, 1.0));
            if gp.max(gq) <= self.residual && tp > tq + 0.1 {
                (tp - 0.5) / (tp - tq) - 0.5
            } else {
                0.0
            }
        });
        let shift = shift.clamp(-1.0, 1.0);
        out.point = middle + point(dx as f64, dy as f64) * shift;

        let level =
            |k: isize, across: isize| cell(k, across).map_or(tp, |i| share(i).0.clamp(0.0, 1.0));
        let along: f64 = [(-1, 1.0), (0, 2.0), (1, 1.0)]
            .iter()
            .map(|&(s, weight)| weight * (level(-1, s) + level(0, s) - level(1, s) - level(2, s)))
            .sum();
        let across: f64 = (-1..=2).map(|k| level(k, -1) - level(k, 1)).sum::<f64>() * 2.0;
        out.good = fits && along.abs() >= across.abs() * 0.9;
        out
    }
}

/// Bordo di una striscia sottile, rispetto al centro della sua prima cella: le
/// celle si contano da quella accanto al bordo cercato verso l'interno.
/// `cell` restituisce copertura, appartenenza alla striscia e se dall'altra
/// parte c'è lo stesso colore. Il risultato è lo spostamento del bordo verso
/// l'interno rispetto al lato del reticolo.
fn strip(cell: impl Fn(isize) -> Option<(f64, bool, bool)>) -> Option<f64> {
    let (mut width, mut moment) = (0.0, 0.0);
    let mut add = |k: isize, t: f64| {
        let t = t.clamp(0.0, 1.0);
        width += t;
        moment += t * k as f64;
    };
    add(-1, cell(-1)?.0);
    let mut k = 0;
    loop {
        let (t, inside, same) = cell(k)?;
        if !inside && !same {
            return None;
        }
        add(k, t);
        if !inside {
            break;
        }
        k += 1;
        if k > DEPTH + 1 {
            return None;
        }
    }
    (width > 0.2).then_some(moment / width - width / 2.0 + 0.5)
}

/// Un confine è sfumato se quasi ogni gradino del reticolo ha accanto un pixel
/// misto. Un lato allineato ai pixel non ne ha, ma non ha nemmeno gradini. Con
/// pochi gradini decidono i lati: in un rettangolo i soli gradini sono gli
/// angoli, dove la copertura si legge male. Serve però un contrasto che distingua
/// la copertura dal rumore.
fn is_smooth(crossings: &[Crossing], contrast: f32) -> bool {
    let (mut turns, mut mixed) = (0, 0);
    for pair in crossings.windows(2) {
        if pair[0].vertical != pair[1].vertical {
            turns += 1;
            mixed += usize::from(pair[0].mixed || pair[1].mixed);
        }
    }
    if turns == 0 {
        return crossings.iter().any(|c| c.mixed);
    }
    let sides = crossings.iter().filter(|c| c.mixed).count();
    mixed * 5 >= turns * 3 || contrast > CLEAR && sides * 2 > crossings.len()
}

/// Attenua le oscillazioni lasciate dal JPEG. Dopo ogni campione avvicinato ai
/// suoi vicini, un passo opposto evita che la forma si restringa (Taubin).
fn relax(points: &[Point], closed: bool) -> Vec<Point> {
    let n = points.len();
    if n < 6 {
        return points.to_vec();
    }
    let step = |from: &[Point], amount: f64| -> Vec<Point> {
        (0..n)
            .map(|i| {
                if !closed && (i == 0 || i == n - 1) {
                    return from[i];
                }
                let sides = (from[(i + n - 1) % n] + from[(i + 1) % n]) * 0.5;
                from[i] * (1.0 - amount) + sides * amount
            })
            .collect()
    };
    step(&step(points, 0.5), -0.53)
}

fn middle(a: Vertex, b: Vertex) -> Point {
    point(
        (f64::from(a.0) + f64::from(b.0)) / 2.0,
        (f64::from(a.1) + f64::from(b.1)) / 2.0,
    )
}
