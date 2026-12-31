use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use svi_cli::{Engine, Error, decode};
use svi_core::Limits;

/// Simply Vectorize It: da immagine raster a SVG.
#[derive(Parser)]
#[command(name = "svi", version)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Converte PNG, JPEG, BMP o GIF in SVG.
    Convert {
        input: PathBuf,
        output: PathBuf,
        /// Motore. VTracer è provvisorio, finché non esiste quello del progetto.
        #[arg(long, value_enum, default_value_t = EngineArg::Vtracer)]
        engine: EngineArg,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum EngineArg {
    Vtracer,
    VtracerCutout,
}

fn main() -> ExitCode {
    let Command::Convert {
        input,
        output,
        engine,
    } = Args::parse().command;
    let engine = match engine {
        EngineArg::Vtracer => Engine::Vtracer,
        EngineArg::VtracerCutout => Engine::VtracerCutout,
    };
    match convert(&input, &output, engine) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("errore: {error}");
            ExitCode::FAILURE
        }
    }
}

fn convert(input: &PathBuf, output: &PathBuf, engine: Engine) -> Result<(), Error> {
    let bytes =
        std::fs::read(input).map_err(|error| Error(format!("{}: {error}", input.display())))?;
    let image = decode(&bytes, &Limits::default())?;
    let svg = engine.vectorize(&image)?;
    std::fs::write(output, svg).map_err(|error| Error(format!("{}: {error}", output.display())))
}
