//! Corpus: sorgenti, varianti e immagini di ingresso.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use svi_core::{Limits, RgbaImage};

use crate::Result;
use crate::photo::{self, Light};
use crate::raster::Vector;

pub const SIZES: [u32; 4] = [48, 128, 256, 512];

/// Come viene prodotta l'immagine di ingresso a partire dall'SVG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// Senza anti-aliasing.
    Crisp,
    /// Con anti-aliasing.
    Smooth,
    /// Con anti-aliasing, poi JPEG 4:2:0 alla qualità indicata.
    Jpeg(u8),
}

impl Variant {
    pub const ALL: [Self; 4] = [Self::Crisp, Self::Smooth, Self::Jpeg(85), Self::Jpeg(50)];

    pub fn name(self) -> String {
        match self {
            Self::Crisp => "netto".to_owned(),
            Self::Smooth => "aa".to_owned(),
            Self::Jpeg(quality) => format!("jpeg{quality}"),
        }
    }

    /// JPEG non ha trasparenza: ingresso e riferimento stanno su bianco.
    pub fn on_white(self) -> bool {
        matches!(self, Self::Jpeg(_))
    }
}

#[derive(Deserialize)]
struct Manifest {
    immagini: Vec<Entry>,
}

#[derive(Deserialize, Clone)]
pub struct Entry {
    pub id: String,
    pub file: String,
    pub categoria: String,
    pub sha256: Option<String>,
    /// Il disegno si fotografa come se fosse a matita.
    #[serde(default)]
    pub matita: bool,
}

fn manifest(dir: &Path) -> Result<Vec<Entry>> {
    let path = dir.join("manifest.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let manifest: Manifest =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(manifest.immagini)
}

pub struct Drawing {
    pub entry: Entry,
    pub vector: Vector,
}

impl Drawing {
    pub fn input(&self, size: u32, variant: Variant) -> Result<RgbaImage> {
        let side = size as usize;
        let raster =
            self.vector
                .render(side, side, variant != Variant::Crisp, variant.on_white())?;
        if let Variant::Jpeg(quality) = variant {
            let rgb: Vec<u8> = raster.over(255).into_iter().flatten().collect();
            return jpeg(&rgb, size, quality);
        }
        Ok(RgbaImage::new(
            size,
            size,
            raster.to_straight(),
            &Limits::default(),
        )?)
    }

    /// Finta fotografia del disegno su carta.
    pub fn photo(&self, light: Light) -> Result<RgbaImage> {
        let side = photo::SIZE as usize;
        let raster = self.vector.render(side, side, true, true)?;
        jpeg(
            &photo::shoot(&raster, light, self.entry.matita),
            photo::SIZE,
            90,
        )
    }

    /// La stessa scena fotografata di sbieco.
    pub fn tilted(&self, light: Light) -> Result<RgbaImage> {
        let side = photo::SIZE as usize;
        let raster = self.vector.render(side, side, true, true)?;
        jpeg(
            &photo::shoot_tilted(&raster, light, self.entry.matita),
            photo::TILTED,
            90,
        )
    }
}

/// Comprime in JPEG 4:2:0 e decodifica.
fn jpeg(rgb: &[u8], size: u32, quality: u8) -> Result<RgbaImage> {
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, quality);
    encoder.set_sampling_factor(SamplingFactor::F_2_2);
    let side = u16::try_from(size)?;
    encoder.encode(rgb, side, side, ColorType::Rgb)?;
    Ok(svi_cli::decode(&bytes, &Limits::default())?)
}

pub fn synthetic(root: &Path) -> Result<Vec<Drawing>> {
    drawings(&root.join("corpus/synthetic"))
}

/// Disegni da fotografare.
pub fn on_paper(root: &Path) -> Result<Vec<Drawing>> {
    drawings(&root.join("corpus/photo"))
}

/// Disegni da eseguire con un plotter: un'unità è un millimetro.
pub fn to_plot(root: &Path) -> Result<Vec<Drawing>> {
    drawings(&root.join("corpus/plotter"))
}

/// Lato e varianti dei disegni per il plotter.
pub const PLOT_SIZE: u32 = 800;
pub const PLOT_VARIANTS: [Variant; 2] = [Variant::Smooth, Variant::Jpeg(85)];

fn drawings(dir: &Path) -> Result<Vec<Drawing>> {
    manifest(dir)?
        .into_iter()
        .map(|entry| {
            let svg = fs::read_to_string(dir.join(&entry.file))
                .map_err(|e| format!("{}: {e}", entry.file))?;
            let vector = Vector::parse(&svg).map_err(|e| format!("{}: {e}", entry.file))?;
            Ok(Drawing { entry, vector })
        })
        .collect()
}

/// Immagini reali. L'impronta del file deve corrispondere al manifest.
pub fn real(root: &Path) -> Result<Vec<(Entry, RgbaImage)>> {
    let dir = root.join("corpus/real");
    manifest(&dir)?
        .into_iter()
        .map(|entry| {
            let bytes =
                fs::read(dir.join(&entry.file)).map_err(|e| format!("{}: {e}", entry.file))?;
            if entry.sha256.as_deref() != Some(&hex_digest(&bytes)) {
                return Err(format!("{}: impronta diversa dal manifest", entry.file).into());
            }
            let image = svi_cli::decode(&bytes, &Limits::default())
                .map_err(|e| format!("{}: {e}", entry.file))?;
            Ok((entry, image))
        })
        .collect()
}

pub fn case_id(image: &str, size: u32, variant: Variant) -> String {
    format!("{image}@{size}-{}", variant.name())
}

fn hex_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn photo_id(image: &str, light: Light) -> String {
    format!("{image}-{}", light.name())
}

pub fn tilted_id(image: &str, light: Light) -> String {
    format!("{image}-{}-sbieco", light.name())
}

/// Impronte dei pixel di ingresso di ogni caso sintetico, di ogni finta foto e
/// di ogni disegno per il plotter.
pub fn hashes(
    drawings: &[Drawing],
    on_paper: &[Drawing],
    to_plot: &[Drawing],
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for drawing in to_plot {
        for variant in PLOT_VARIANTS {
            let image = drawing.input(PLOT_SIZE, variant)?;
            out.insert(
                case_id(&drawing.entry.id, PLOT_SIZE, variant),
                hex_digest(image.pixels()),
            );
        }
    }
    for drawing in on_paper {
        for light in Light::ALL {
            let image = drawing.photo(light)?;
            let id = photo_id(&drawing.entry.id, light);
            out.insert(id, hex_digest(image.pixels()));
            let id = tilted_id(&drawing.entry.id, light);
            out.insert(id, hex_digest(drawing.tilted(light)?.pixels()));
        }
    }
    for drawing in drawings {
        for size in SIZES {
            for variant in Variant::ALL {
                let image = drawing.input(size, variant)?;
                out.insert(
                    case_id(&drawing.entry.id, size, variant),
                    hex_digest(image.pixels()),
                );
            }
        }
    }
    Ok(out)
}
