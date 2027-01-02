use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use svi_bench::metrics::plot::Reference;
use svi_bench::photo::Light;
use svi_bench::raster::Vector;
use svi_bench::run::{CaseResult, Settings};
use svi_bench::{Result, corpus, report, run};
use svi_core::RgbaImage;

#[global_allocator]
static ALLOC: svi_bench::alloc::PeakAlloc = svi_bench::alloc::PeakAlloc;

/// Misura la qualità della vettorizzazione.
#[derive(Parser)]
#[command(name = "svi-bench", version)]
struct Args {
    /// Cartella con `corpus/` e `reference/`.
    #[arg(long, default_value = "bench", global = true)]
    root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Esegue il benchmark e scrive `report.md` e `results.json`.
    Run {
        #[arg(long, default_value = "bench/out")]
        out: PathBuf,
        /// Solo 48 e 128 px, varianti `netto`, `aa` e `jpeg50`, senza immagini reali.
        #[arg(long)]
        quick: bool,
        /// Ripetizioni per la misura del tempo.
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..=100))]
        repeats: u32,
    },
    /// Fallisce se la qualità differisce dalla linea di base.
    Compare {
        baseline: PathBuf,
        current: PathBuf,
        /// Tolleranza relativa.
        #[arg(long, default_value_t = 0.01)]
        tolerance: f64,
    },
    /// Confronta un SVG a linee con il disegno originale.
    Plot {
        original: PathBuf,
        result: PathBuf,
        /// Larghezza del disegno, in millimetri.
        #[arg(long, default_value_t = 200.0)]
        width_mm: f64,
        /// Larghezza massima di una linea sola, in millimetri.
        #[arg(long, default_value_t = 1.5)]
        max_line: f64,
    },
    /// Verifica che il corpus generato corrisponda alle impronte salvate.
    Corpus {
        /// Riscrive le impronte invece di verificarle.
        #[arg(long)]
        update: bool,
        /// Salva anche i raster di ingresso come PNG in questa cartella.
        #[arg(long)]
        export: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match execute(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("errore: {error}");
            ExitCode::FAILURE
        }
    }
}

fn execute(args: Args) -> Result<()> {
    match args.command {
        Command::Run {
            out,
            quick,
            repeats,
        } => {
            let repeats = repeats as usize;
            let results = run::run(&args.root, &Settings { quick, repeats })?;
            fs::create_dir_all(&out)?;
            let text = report::markdown(&results, quick, repeats)?;
            fs::write(out.join("report.md"), text)?;
            // Una riga per caso: le differenze restano leggibili in git.
            let lines: Vec<String> = results
                .iter()
                .map(serde_json::to_string)
                .collect::<std::result::Result<_, _>>()?;
            fs::write(
                out.join("results.json"),
                format!("[\n{}\n]\n", lines.join(",\n")),
            )?;
            println!("{} risultati in {}", results.len(), out.display());
            let failed = results.iter().filter(|r| r.error.is_some()).count();
            if failed > 0 {
                return Err(format!("{failed} conversioni fallite: vedi report.md").into());
            }
        }
        Command::Compare {
            baseline,
            current,
            tolerance,
        } => {
            let differences = report::differences(&read(&baseline)?, &read(&current)?, tolerance)?;
            for difference in differences.iter().take(50) {
                eprintln!("{difference}");
            }
            if !differences.is_empty() {
                return Err(format!("{} valori diversi", differences.len()).into());
            }
            println!("Qualità uguale alla linea di base");
        }
        Command::Plot {
            original,
            result,
            width_mm,
            max_line,
        } => {
            let vector = Vector::parse(&fs::read_to_string(&original)?)?;
            let reference = Reference::new(&vector, width_mm, max_line)?;
            let quality = reference.measure(&fs::read_to_string(&result)?)?;
            println!("{}", serde_json::to_string(&quality)?);
        }
        Command::Corpus { update, export } => {
            let drawings = corpus::synthetic(&args.root)?;
            let on_paper = corpus::on_paper(&args.root)?;
            let to_plot = corpus::to_plot(&args.root)?;
            let hashes = corpus::hashes(&drawings, &on_paper, &to_plot)?;
            let path = args.root.join("corpus/synthetic/hashes.json");
            if update {
                fs::write(
                    &path,
                    format!("{}\n", serde_json::to_string_pretty(&hashes)?),
                )?;
            } else {
                let saved = serde_json::from_str(&fs::read_to_string(&path)?)?;
                if hashes != saved {
                    let changed = hashes
                        .iter()
                        .filter(|(k, v)| saved.get(*k) != Some(*v))
                        .count();
                    return Err(format!("corpus diverso dalle impronte: {changed} casi").into());
                }
            }
            corpus::real(&args.root)?;
            if let Some(dir) = export {
                export_inputs(&drawings, &on_paper, &to_plot, &dir)?;
            }
            println!("Corpus valido: {} casi generati", hashes.len());
        }
    }
    Ok(())
}

fn read(path: &Path) -> Result<Vec<CaseResult>> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?)
}

fn export_inputs(
    drawings: &[corpus::Drawing],
    on_paper: &[corpus::Drawing],
    to_plot: &[corpus::Drawing],
    dir: &Path,
) -> Result<()> {
    fs::create_dir_all(dir)?;
    let save = |name: String, input: RgbaImage| {
        image::save_buffer(
            dir.join(format!("{name}.png")),
            input.pixels(),
            input.width(),
            input.height(),
            image::ExtendedColorType::Rgba8,
        )
    };
    for drawing in on_paper {
        for light in Light::ALL {
            let name = corpus::photo_id(&drawing.entry.id, light);
            save(name, drawing.photo(light)?)?;
            let name = corpus::tilted_id(&drawing.entry.id, light);
            save(name, drawing.tilted(light)?)?;
        }
    }
    for drawing in to_plot {
        for variant in corpus::PLOT_VARIANTS {
            let name = corpus::case_id(&drawing.entry.id, corpus::PLOT_SIZE, variant);
            save(name, drawing.input(corpus::PLOT_SIZE, variant)?)?;
        }
    }
    for drawing in drawings {
        for size in corpus::SIZES {
            for variant in corpus::Variant::ALL {
                let name = corpus::case_id(&drawing.entry.id, size, variant);
                save(name, drawing.input(size, variant)?)?;
            }
        }
    }
    Ok(())
}
