//! Prove sull'intero percorso, con il corpus del repository.

use std::path::Path;
use std::slice::from_ref;

use svi_bench::{corpus, report, run};

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../bench"))
}

/// Gli SVG originali, usati come risultato, devono ottenere il punteggio ideale.
#[test]
fn originals_score_perfectly() {
    for drawing in corpus::synthetic(root()).unwrap() {
        let file = root().join("corpus/synthetic").join(&drawing.entry.file);
        let svg = std::fs::read_to_string(file).unwrap();
        let q = run::measure(&drawing, 48, false, &svg).unwrap();
        let id = &drawing.entry.id;
        assert_eq!((q.delta_e_mean, q.delta_e_p95), (0.0, 0.0), "{id}");
        assert!((q.ssim.unwrap() - 1.0).abs() < 1e-9, "{id}");
        assert_eq!(q.missing_mean, Some(0.0), "{id}");
        assert_eq!(q.spurious_mean, Some(0.0), "{id}");
        assert_eq!(q.gap_area.unwrap_or(0.0), 0.0, "{id}");
        assert_eq!(q.seam_alpha.unwrap_or(0.0), 0.0, "{id}");
        assert_eq!(Some(q.nodes), q.reference_nodes, "{id}");
    }
}

#[test]
fn real_images_match_the_manifest() {
    assert!(!corpus::real(root()).unwrap().is_empty());
}

#[test]
fn comparison_detects_changes() {
    let drawings = corpus::synthetic(root()).unwrap();
    let quality = run::measure(&drawings[0], 48, false, SQUARE).unwrap();
    let case = run::CaseResult {
        engine: "prova".into(),
        case: "x".into(),
        image: "x".into(),
        category: "x".into(),
        size: Some(48),
        variant: "aa".into(),
        quality: Some(quality),
        error: None,
        time_ms: Some(1.0),
        peak_mib: None,
    };
    let mut changed = case.clone();
    changed.time_ms = Some(900.0);
    let same = report::differences(from_ref(&case), from_ref(&changed), 0.01).unwrap();
    assert!(same.is_empty(), "il tempo non conta");
    changed.quality.as_mut().unwrap().nodes += 1.0;
    let found = report::differences(from_ref(&case), &[changed], 0.01).unwrap();
    assert_eq!(found.len(), 1);
    assert!(report::differences(&[case], &[], 0.01).is_err());
}

const SQUARE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><path d="M2 2H8V8H2Z"/></svg>"#;
