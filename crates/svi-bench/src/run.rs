//! Esecuzione dei motori e calcolo delle metriche.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use svi_cli::Engine;
use svi_core::{Crop, Limits, Plotter, RgbaImage};

use crate::Result;
use crate::alloc::peak_during;
use crate::corpus::{self, Drawing, Variant, case_id};
use crate::metrics::contour::{self, Contours, Direction};
use crate::metrics::plot::{PlotQuality, Reference};
use crate::metrics::{banding, color, coverage, nodes, ssim};
use crate::photo::{self, Light};
use crate::raster::{Raster, Vector};

pub struct Settings {
    /// Solo 48 e 128 px, varianti `netto`, `aa` e `jpeg50`, senza immagini reali.
    pub quick: bool,
    /// Ripetizioni su cui calcolare il tempo mediano.
    pub repeats: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseResult {
    pub engine: String,
    pub case: String,
    pub image: String,
    pub category: String,
    /// `None` per le immagini reali.
    pub size: Option<u32>,
    pub variant: String,
    /// Metriche di qualità; `None` se la conversione è fallita.
    pub quality: Option<Quality>,
    /// Solo per i motori che disegnano linee, al posto di `quality`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot: Option<PlotQuality>,
    pub error: Option<String>,
    /// Assenti per gli SVG prodotti da motori esterni.
    pub time_ms: Option<f64>,
    pub peak_mib: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quality {
    pub delta_e_mean: f64,
    pub delta_e_p95: f64,
    pub delta_e_edge: Option<f64>,
    pub delta_e_flat: Option<f64>,
    pub ssim: Option<f64>,
    pub banding: Option<f64>,
    pub missing_mean: Option<f64>,
    pub missing_p95: Option<f64>,
    pub missing_share: Option<f64>,
    pub spurious_mean: Option<f64>,
    pub spurious_p95: Option<f64>,
    pub spurious_share: Option<f64>,
    pub nodes: f64,
    pub paths: f64,
    /// Nodi dell'SVG originale, solo per l'insieme sintetico.
    pub reference_nodes: Option<f64>,
    pub gap_area: Option<f64>,
    pub seam_alpha: Option<f64>,
    pub svg_bytes: f64,
}

impl Quality {
    /// Nome e valore di ogni metrica, per i confronti tra esecuzioni.
    pub fn fields(&self) -> [(&'static str, Option<f64>); 17] {
        [
            ("delta_e_mean", Some(self.delta_e_mean)),
            ("delta_e_p95", Some(self.delta_e_p95)),
            ("delta_e_edge", self.delta_e_edge),
            ("delta_e_flat", self.delta_e_flat),
            ("ssim", self.ssim),
            ("banding", self.banding),
            ("missing_mean", self.missing_mean),
            ("missing_p95", self.missing_p95),
            ("missing_share", self.missing_share),
            ("spurious_mean", self.spurious_mean),
            ("spurious_p95", self.spurious_p95),
            ("spurious_share", self.spurious_share),
            ("nodes", Some(self.nodes)),
            ("paths", Some(self.paths)),
            ("gap_area", self.gap_area),
            ("seam_alpha", self.seam_alpha),
            ("svg_bytes", Some(self.svg_bytes)),
        ]
    }
}

/// Disegni a tratteggio fitto: un plotter non ne distingue le linee.
const CROWDED: [&str; 4] = ["tratteggio", "colline", "sfera", "vaso"];

/// Categoria delle finte foto di sbieco.
pub const TILTED: &str = "sbieco";

/// Contro cosa si misura un gruppo di casi.
enum Subject<'a> {
    Synthetic {
        drawing: &'a Drawing,
        size: usize,
        on_white: bool,
    },
    Real(&'a RgbaImage),
    /// Un disegno da eseguire con un plotter.
    Plot(&'a Drawing, Plotter),
}

struct Unit<'a> {
    subject: Subject<'a>,
    jobs: Vec<(CaseResult, String)>,
}

/// Riferimento di un gruppo di casi.
enum Yardstick {
    Shapes(Box<Truth>),
    Lines(Box<Reference>),
}

impl Yardstick {
    fn new(subject: &Subject) -> Result<Self> {
        if let Subject::Plot(drawing, plotter) = subject {
            let reference = Reference::new(&drawing.vector, plotter.width, plotter.max_line)?;
            return Ok(Self::Lines(Box::new(reference)));
        }
        Ok(Self::Shapes(Box::new(Truth::new(subject)?)))
    }

    fn measure(&self, case: &mut CaseResult, svg: &str) -> Result<()> {
        match self {
            Self::Shapes(truth) => case.quality = Some(truth.measure(svg)?),
            Self::Lines(reference) => case.plot = Some(reference.measure(svg)?),
        }
        Ok(())
    }
}

/// Riferimento già rasterizzato, condiviso dai casi di un gruppo.
struct Truth {
    raster: Raster,
    edges: Vec<bool>,
    solid: Vec<bool>,
    solid_fine: Vec<bool>,
    contours: Option<Contours>,
    nodes: Option<f64>,
}

impl Truth {
    fn new(subject: &Subject) -> Result<Self> {
        match *subject {
            Subject::Synthetic {
                drawing,
                size,
                on_white,
            } => {
                let render =
                    |side, antialias| drawing.vector.render(side, side, antialias, on_white);
                let raster = render(size, true)?;
                let fine = render(size * coverage::SCALE, false)?;
                Ok(Self {
                    edges: color::edge_mask(&raster),
                    solid: coverage::solid_mask(&raster, 1),
                    solid_fine: coverage::solid_mask(&fine, coverage::SCALE),
                    contours: Some(Contours::new(&render(size * contour::SCALE, false)?)),
                    nodes: Some(nodes::count(drawing.vector.tree()).0 as f64),
                    raster,
                })
            }
            Subject::Real(image) => {
                let (w, h) = (image.width() as usize, image.height() as usize);
                let raster = Raster::from_straight(w, h, image.pixels());
                let solid = coverage::solid_mask(&raster, 1);
                let s = coverage::SCALE;
                let solid_fine = (0..w * h * s * s)
                    .map(|i| solid[i / (w * s) / s * w + i % (w * s) / s])
                    .collect();
                Ok(Self {
                    edges: color::edge_mask(&raster),
                    solid,
                    solid_fine,
                    contours: None,
                    nodes: None,
                    raster,
                })
            }
            Subject::Plot(..) => Err("le linee si misurano con `Reference`".into()),
        }
    }

    fn measure(&self, svg: &str) -> Result<Quality> {
        let vector = Vector::parse(svg)?;
        let (w, h) = (self.raster.width, self.raster.height);
        let result = vector.render(w, h, true, false)?;
        let color = color::compare(&self.raster, &result, &self.edges);
        let fine = vector.render(w * coverage::SCALE, h * coverage::SCALE, false, false)?;
        let (missing, spurious) = match &self.contours {
            Some(reference) => {
                let large = vector.render(w * contour::SCALE, h * contour::SCALE, false, false)?;
                let error = contour::compare(reference, &Contours::new(&large));
                (error.missing, error.spurious)
            }
            None => (None, None),
        };
        let pick = |d: &Option<Direction>, f: fn(&Direction) -> f64| d.as_ref().map(f);
        let (node_count, path_count) = nodes::count(vector.tree());
        Ok(Quality {
            delta_e_mean: color.mean,
            delta_e_p95: color.p95,
            delta_e_edge: color.edge,
            delta_e_flat: color.flat,
            ssim: ssim::ssim(&self.raster, &result),
            banding: banding::share(&self.raster, &result, &self.edges),
            missing_mean: pick(&missing, |d| d.mean),
            missing_p95: pick(&missing, |d| d.p95),
            missing_share: pick(&missing, |d| d.unmatched),
            spurious_mean: pick(&spurious, |d| d.mean),
            spurious_p95: pick(&spurious, |d| d.p95),
            spurious_share: pick(&spurious, |d| d.unmatched),
            nodes: node_count as f64,
            paths: path_count as f64,
            reference_nodes: self.nodes,
            gap_area: coverage::deficit(&self.solid_fine, &fine)
                .map(|samples| samples / coverage::SCALE.pow(2) as f64),
            seam_alpha: coverage::deficit(&self.solid, &result),
            svg_bytes: svg.len() as f64,
        })
    }
}

/// Misura un SVG contro un disegno del corpus.
pub fn measure(drawing: &Drawing, size: usize, on_white: bool, svg: &str) -> Result<Quality> {
    let subject = Subject::Synthetic {
        drawing,
        size,
        on_white,
    };
    Truth::new(&subject)?.measure(svg)
}

/// SVG di motori esterni: `reference/<motore>/<caso>.svg`.
fn external(root: &Path) -> Result<BTreeMap<String, BTreeMap<String, String>>> {
    let dir = root.join("reference");
    let mut engines = BTreeMap::new();
    if !dir.is_dir() {
        return Ok(engines);
    }
    for entry in fs::read_dir(&dir)? {
        let path = entry?.path();
        let (true, Some(name)) = (path.is_dir(), path.file_name()) else {
            continue;
        };
        let name = name.to_string_lossy().into_owned();
        if Engine::named(&name) {
            return Err(format!("reference/{name}: nome riservato a un motore interno").into());
        }
        let mut files = BTreeMap::new();
        for file in fs::read_dir(&path)? {
            let file = file?.path();
            if file.extension().is_some_and(|e| e == "svg")
                && let Some(stem) = file.file_stem()
            {
                files.insert(
                    stem.to_string_lossy().into_owned(),
                    fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?,
                );
            }
        }
        engines.insert(name, files);
    }
    Ok(engines)
}

struct Runner {
    repeats: usize,
    external: BTreeMap<String, BTreeMap<String, String>>,
}

impl Runner {
    /// Converte un caso con ogni motore, uno alla volta, per tempi e memoria.
    fn convert(
        &mut self,
        engines: &[Engine],
        case: &CaseResult,
        image: &RgbaImage,
    ) -> Vec<(CaseResult, String)> {
        let mut jobs = Vec::new();
        for engine in engines {
            let mut result = CaseResult {
                engine: engine.name().to_owned(),
                ..case.clone()
            };
            let (svg, peak) = peak_during(|| engine.vectorize(image));
            let svg = match svg {
                Ok(svg) => {
                    let mut times: Vec<f64> = (0..self.repeats)
                        .map(|_| {
                            let start = Instant::now();
                            let _ = std::hint::black_box(engine.vectorize(image));
                            start.elapsed().as_secs_f64() * 1e3
                        })
                        .collect();
                    result.time_ms = crate::metrics::percentile(&mut times, 0.5);
                    result.peak_mib = Some(peak as f64 / (1024.0 * 1024.0));
                    svg
                }
                Err(error) => {
                    result.error = Some(error.to_string());
                    String::new()
                }
            };
            jobs.push((result, svg));
        }
        for (name, files) in &mut self.external {
            if let Some(svg) = files.remove(&case.case) {
                let result = CaseResult {
                    engine: name.clone(),
                    ..case.clone()
                };
                jobs.push((result, svg));
            }
        }
        jobs
    }
}

pub fn run(root: &Path, settings: &Settings) -> Result<Vec<CaseResult>> {
    let drawings = corpus::synthetic(root)?;
    let to_plot = corpus::to_plot(root)?;
    let (real, on_paper) = if settings.quick {
        (Vec::new(), Vec::new())
    } else {
        (corpus::real(root)?, corpus::on_paper(root)?)
    };
    let (sizes, variants): (&[u32], &[Variant]) = if settings.quick {
        (
            &corpus::SIZES[..2],
            &[Variant::Crisp, Variant::Smooth, Variant::Jpeg(50)],
        )
    } else {
        (&corpus::SIZES, &Variant::ALL)
    };
    let mut runner = Runner {
        repeats: settings.repeats,
        external: external(root)?,
    };
    let case = |entry: &corpus::Entry, id: String, size, variant: &str| CaseResult {
        engine: String::new(),
        case: id,
        image: entry.id.clone(),
        category: entry.categoria.clone(),
        size,
        variant: variant.to_owned(),
        quality: None,
        plot: None,
        error: None,
        time_ms: None,
        peak_mib: None,
    };

    let mut units: Vec<Unit> = Vec::new();
    for drawing in &drawings {
        let transparent = !drawing.vector.render(64, 64, true, false)?.is_opaque();
        for &size in sizes {
            // Le varianti con lo stesso riferimento formano un solo gruppo.
            let mut groups: BTreeMap<bool, Vec<(CaseResult, String)>> = BTreeMap::new();
            for &variant in variants {
                let id = case_id(&drawing.entry.id, size, variant);
                let case = case(&drawing.entry, id, Some(size), &variant.name());
                let jobs = runner.convert(&Engine::ALL, &case, &drawing.input(size, variant)?);
                groups
                    .entry(transparent && variant.on_white())
                    .or_default()
                    .extend(jobs);
            }
            units.extend(groups.into_iter().map(|(on_white, jobs)| Unit {
                subject: Subject::Synthetic {
                    drawing,
                    size: size as usize,
                    on_white,
                },
                jobs,
            }));
        }
    }
    let frame = Crop {
        corners: photo::frame(),
        turns: 0,
    };
    for drawing in &on_paper {
        let mut jobs = Vec::new();
        for light in Light::ALL {
            let entry = &drawing.entry;
            let id = corpus::photo_id(&entry.id, light);
            let case = case(entry, id, None, light.name());
            jobs.extend(runner.convert(&Engine::PHOTO, &case, &drawing.photo(light)?));
            // Di sbieco, raddrizzata con gli angoli giusti.
            let mut case = case;
            case.case = corpus::tilted_id(&entry.id, light);
            case.category = TILTED.to_owned();
            let straight = drawing.tilted(light)?.crop(&frame, &Limits::default())?;
            jobs.extend(runner.convert(&[Engine::SviPaper], &case, &straight));
        }
        units.push(Unit {
            subject: Subject::Synthetic {
                drawing,
                size: photo::SIZE as usize,
                on_white: true,
            },
            jobs,
        });
    }
    let plotted = |engine: Engine| engine.plotter().unwrap_or_default();
    for drawing in &to_plot {
        let mut jobs = Vec::new();
        for variant in corpus::PLOT_VARIANTS {
            let size = corpus::PLOT_SIZE;
            let id = case_id(&drawing.entry.id, size, variant);
            let case = case(&drawing.entry, id, None, &variant.name());
            let input = drawing.input(size, variant)?;
            jobs.extend(runner.convert(&[Engine::SviPlotter], &case, &input));
        }
        let subject = Subject::Plot(drawing, plotted(Engine::SviPlotter));
        units.push(Unit { subject, jobs });
    }
    for drawing in on_paper
        .iter()
        .filter(|d| !CROWDED.contains(&d.entry.id.as_str()))
    {
        let mut jobs = Vec::new();
        for light in Light::ALL {
            let id = corpus::photo_id(&drawing.entry.id, light);
            let case = case(&drawing.entry, id, None, light.name());
            let input = drawing.photo(light)?;
            jobs.extend(runner.convert(&[Engine::SviPaperPlotter], &case, &input));
        }
        let subject = Subject::Plot(drawing, plotted(Engine::SviPaperPlotter));
        units.push(Unit { subject, jobs });
    }
    for (entry, image) in &real {
        let case = case(entry, entry.id.clone(), None, "originale");
        let jobs = runner.convert(&Engine::ALL, &case, image);
        units.push(Unit {
            subject: Subject::Real(image),
            jobs,
        });
    }
    // In modalità ridotta è normale che alcuni riferimenti restino inutilizzati.
    if !settings.quick
        && let Some((engine, case)) = runner
            .external
            .iter()
            .find_map(|(engine, files)| files.keys().next().map(|case| (engine, case)))
    {
        return Err(format!("reference/{engine}/{case}.svg: nessun caso con questo nome").into());
    }
    measure_all(&units)
}

/// Le metriche non sono cronometrate, quindi si calcolano in parallelo.
fn measure_all(units: &[Unit]) -> Result<Vec<CaseResult>> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| -> Result<()> {
                    while let Some(unit) = units.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let yardstick = Yardstick::new(&unit.subject)?;
                        for (case, svg) in &unit.jobs {
                            let mut case = case.clone();
                            if case.error.is_none()
                                && let Err(error) = yardstick.measure(&mut case, svg)
                            {
                                case.error = Some(format!("SVG non valido: {error}"));
                            }
                            results.lock().map_err(|_| "calcolo interrotto")?.push(case);
                        }
                    }
                    Ok(())
                })
            })
            .collect();
        for handle in handles {
            handle.join().map_err(|_| "calcolo interrotto")??;
        }
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(())
    })?;
    let mut results = results.into_inner().map_err(|_| "calcolo interrotto")?;
    results.sort_by(|a, b| (&a.engine, &a.case).cmp(&(&b.engine, &b.case)));
    Ok(results)
}
