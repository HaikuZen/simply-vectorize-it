use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use svi_cli::{Engine, Error, decode, vectorize};
use svi_core::{Crop, Hatch, Limits, Options, PlotStats, Plotter, RgbaImage};

/// Simply Vectorize It: da immagine raster a SVG.
#[derive(Parser)]
#[command(name = "svi", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Converte PNG, JPEG, BMP o GIF in SVG.
    Convert {
        input: PathBuf,
        output: PathBuf,
        /// Gli altri parametri valgono solo per il motore `svi`.
        #[arg(long, value_enum, default_value_t = EngineArg::Svi)]
        engine: EngineArg,
        #[command(flatten)]
        tuning: Tuning,
        #[command(flatten)]
        framing: Framing,
        #[command(flatten)]
        plotting: Plotting,
    },
}

/// Vale per tutti i motori.
#[derive(Args)]
struct Framing {
    /// Ritaglia un'area e la raddrizza: `auto` cerca un foglio fotografato,
    /// altrimenti `x,y` dei quattro angoli in pixel, in senso orario da quello che
    /// va in alto a sinistra: `x1,y1,x2,y2,x3,y3,x4,y4`.
    #[arg(long, value_parser = corners, allow_hyphen_values = true)]
    crop: Option<Area>,
    /// Gira l'immagine in senso orario, dopo il ritaglio.
    #[arg(long, default_value = "0", value_parser = ["0", "90", "180", "270"])]
    rotate: String,
}

#[derive(Clone, Copy)]
enum Area {
    Sheet,
    Corners([[f64; 2]; 4]),
}

fn corners(text: &str) -> Result<Area, String> {
    if text == "auto" {
        return Ok(Area::Sheet);
    }
    let values: Result<Vec<f64>, _> = text.split(',').map(|v| v.trim().parse()).collect();
    match values.as_deref() {
        Ok(&[a, b, c, d, e, f, g, h]) => Ok(Area::Corners([[a, b], [c, d], [e, f], [g, h]])),
        _ => Err("servono `auto` oppure otto numeri separati da virgole".to_owned()),
    }
}

impl Framing {
    fn apply(&self, image: RgbaImage) -> Result<RgbaImage, Error> {
        let turns = (self.rotate.parse::<u16>().unwrap_or(0) / 90) as u8;
        let corners = match self.crop {
            None if turns == 0 => return Ok(image),
            None => image.whole(),
            Some(Area::Corners(corners)) => corners,
            Some(Area::Sheet) => image
                .sheet()
                .ok_or_else(|| Error("foglio non trovato: indicare gli angoli".to_owned()))?,
        };
        image
            .crop(&Crop { corners, turns }, &Limits::default())
            .map_err(|error| Error(error.to_string()))
    }
}

#[derive(Args)]
struct Tuning {
    /// Numero massimo di colori, da 1 a 256. Se manca è stimato.
    #[arg(long)]
    colors: Option<u16>,
    /// Le regioni con meno pixel di così si fondono con una vicina.
    #[arg(long, default_value_t = Options::default().min_area)]
    min_area: u32,
    /// Con JPEG e trame, da 0 (zone piatte e lettere pulite) a 100 (volti e
    /// sfumature fedeli, più nodi). Se manca dipende dall'immagine.
    #[arg(long)]
    detail: Option<u8>,
    /// Distanza massima tra curva e bordo dei pixel, da 0.1 a 10.
    #[arg(long, default_value_t = Options::default().tolerance)]
    tolerance: f64,
    /// Cifre decimali delle coordinate, da 0 a 6.
    #[arg(long, default_value_t = Options::default().precision)]
    precision: u8,
    /// Raggruppa i tracciati dello stesso colore.
    #[arg(long)]
    group_by_color: bool,
    /// Omette i tratti che nascondono le giunzioni tra regioni affiancate.
    #[arg(long)]
    no_seal: bool,
    /// Un colore solo per ogni forma, senza sfumature.
    #[arg(long)]
    no_gradients: bool,
    /// Foto di un disegno su carta: toglie luce, ombre e tavolo e lascia pochi
    /// inchiostri sul bianco, senza sfumature. Non usa `--detail`, e non ha effetto
    /// se la carta non si trova.
    #[arg(long)]
    paper: bool,
}

/// Disegno a sole linee. Le misure sono in millimetri.
#[derive(Args)]
struct Plotting {
    /// Sole linee per un plotter a penna, un livello per colore. I tratti sottili
    /// diventano una linea sola, le zone più larghe il loro contorno.
    #[arg(long)]
    plotter: bool,
    /// Larghezza del disegno, da 10 a 2000.
    #[arg(long, requires = "plotter", default_value_t = Plotter::default().width)]
    width_mm: f64,
    /// Spessore della penna, da 0.05 a 5.
    #[arg(long, requires = "plotter", default_value_t = Plotter::default().pen)]
    pen: f64,
    /// Larghezza oltre la quale un tratto diventa un contorno, da 0 a 50. Si decide
    /// punto per punto.
    #[arg(long, requires = "plotter", default_value_t = Plotter::default().max_line)]
    max_line: f64,
    /// Come riempire le zone più larghe di `--max-line`.
    #[arg(long, requires = "plotter", value_enum, default_value_t = HatchArg::None)]
    hatch: HatchArg,
    /// Distanza tra le linee del retino, da 0.1 a 50. Vale per il colore più scuro: in
    /// quelli chiari si allarga.
    #[arg(long, requires = "plotter", default_value_t = Plotter::default().hatch_step)]
    hatch_step: f64,
    /// Angolo del retino in gradi, da -360 a 360. Ogni penna lo gira di altri 15.
    #[arg(long, requires = "plotter", allow_hyphen_values = true, default_value_t = Plotter::default().hatch_angle)]
    hatch_angle: f64,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum HatchArg {
    /// Solo il contorno.
    None,
    /// Linee parallele.
    Lines,
    /// Due serie di linee perpendicolari.
    Cross,
}

impl Plotting {
    fn options(&self) -> Option<Plotter> {
        self.plotter.then_some(Plotter {
            width: self.width_mm,
            pen: self.pen,
            max_line: self.max_line,
            hatch: match self.hatch {
                HatchArg::None => Hatch::None,
                HatchArg::Lines => Hatch::Lines,
                HatchArg::Cross => Hatch::Cross,
            },
            hatch_step: self.hatch_step,
            hatch_angle: self.hatch_angle,
        })
    }
}

fn summary(stats: &PlotStats) -> String {
    format!(
        "{:.2} m di linee e {:.2} m a penna alzata, {} alzate, {} segmenti, {} penne",
        stats.drawn as f64 / 1e3,
        stats.travel as f64 / 1e3,
        stats.strokes,
        stats.segments,
        stats.pens
    )
    .replace('.', ",")
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum EngineArg {
    /// Motore del progetto.
    Svi,
    /// VTracer con le impostazioni predefinite.
    Vtracer,
    /// VTracer con i confini condivisi.
    VtracerCutout,
}

fn main() -> ExitCode {
    let Command::Convert {
        input,
        output,
        engine,
        tuning,
        framing,
        plotting,
    } = Cli::parse().command;
    match convert(&input, &output, engine, &tuning, &framing, &plotting) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("errore: {error}");
            ExitCode::FAILURE
        }
    }
}

fn convert(
    input: &Path,
    output: &Path,
    engine: EngineArg,
    tuning: &Tuning,
    framing: &Framing,
    plotting: &Plotting,
) -> Result<(), Error> {
    let bytes =
        std::fs::read(input).map_err(|error| Error(format!("{}: {error}", input.display())))?;
    let image = framing.apply(decode(&bytes, &Limits::default())?)?;
    let svg = match engine {
        EngineArg::Svi => {
            let options = Options {
                colors: tuning.colors,
                min_area: tuning.min_area,
                detail: tuning.detail,
                tolerance: tuning.tolerance,
                precision: tuning.precision,
                group_by_color: tuning.group_by_color,
                seal_seams: !tuning.no_seal,
                gradients: !tuning.no_gradients,
                paper: tuning.paper,
                plotter: plotting.options(),
            };
            let drawing = vectorize(&image, &options)?;
            if let Some(stats) = &drawing.plot {
                println!("{}", summary(stats));
            }
            drawing.svg
        }
        EngineArg::Vtracer => Engine::Vtracer.vectorize(&image)?,
        EngineArg::VtracerCutout => Engine::VtracerCutout.vectorize(&image)?,
    };
    std::fs::write(output, svg).map_err(|error| Error(format!("{}: {error}", output.display())))
}
