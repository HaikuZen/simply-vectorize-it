//! Corpus, metriche e report per misurare la qualità della vettorizzazione.

pub mod alloc;
pub mod corpus;
pub mod metrics;
pub mod photo;
pub mod raster;
pub mod report;
pub mod run;

/// Errore con un messaggio destinato a chi usa la riga di comando.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
