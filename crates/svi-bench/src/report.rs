//! Report in Markdown e confronto tra esecuzioni.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::Result;
use crate::corpus::{SIZES, Variant};
use crate::metrics::plot::PlotQuality;
use crate::metrics::{contour, mean, percentile};
use crate::run::{CaseResult, Quality, TILTED};

const HEADER: &str = "| | Casi | ΔE medio | ΔE p95 | ΔE bordi | ΔE piatte | SSIM | Gradini % | Contorni persi, px (oltre 1 px) | Contorni spuri, px (oltre 1 px) | Nodi | Tracciati | Fessure px² | Trasparenza px² |\n| --- | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: | --: |\n";

fn average<'a>(
    cases: impl Iterator<Item = &'a CaseResult>,
    f: impl Fn(&Quality) -> Option<f64>,
) -> Option<f64> {
    let values: Vec<f64> = cases.filter_map(|c| f(c.quality.as_ref()?)).collect();
    mean(&values)
}

fn number(value: Option<f64>, digits: usize) -> String {
    value.map_or_else(
        || "–".to_owned(),
        |v| format!("{v:.digits$}").replace('.', ","),
    )
}

fn percent(value: Option<f64>) -> String {
    value.map_or_else(String::new, |v| {
        format!(" ({}%)", number(Some(v * 100.0), 1))
    })
}

fn row(out: &mut String, label: &str, cases: &[&CaseResult]) {
    let avg = |f: fn(&Quality) -> Option<f64>| average(cases.iter().copied(), f);
    let _ = writeln!(
        out,
        "| {label} | {} | {} | {} | {} | {} | {} | {} | {}{} | {}{} | {} | {} | {} | {} |",
        cases.iter().filter(|c| c.quality.is_some()).count(),
        number(avg(|q| Some(q.delta_e_mean)), 2),
        number(avg(|q| Some(q.delta_e_p95)), 2),
        number(avg(|q| q.delta_e_edge), 2),
        number(avg(|q| q.delta_e_flat), 2),
        number(avg(|q| q.ssim), 4),
        number(avg(|q| q.banding.map(|v| v * 100.0)), 2),
        number(avg(|q| q.missing_mean), 3),
        percent(avg(|q| q.missing_share)),
        number(avg(|q| q.spurious_mean), 3),
        percent(avg(|q| q.spurious_share)),
        number(avg(|q| Some(q.nodes)), 0),
        number(avg(|q| Some(q.paths)), 0),
        number(avg(|q| q.gap_area), 1),
        number(avg(|q| q.seam_alpha), 1),
    );
}

fn table(out: &mut String, groups: &[(String, Vec<&CaseResult>)]) {
    out.push_str(HEADER);
    for (label, cases) in groups.iter().filter(|(_, cases)| !cases.is_empty()) {
        row(out, label, cases);
    }
    out.push('\n');
}

pub fn markdown(all: &[CaseResult], quick: bool, repeats: usize) -> Result<String> {
    let (plotted, results): (Vec<&CaseResult>, Vec<&CaseResult>) = all.iter().partition(|r| {
        let engine = svi_cli::Engine::PLOTTERS
            .iter()
            .find(|e| e.name() == r.engine);
        engine.is_some()
    });
    let results: Vec<CaseResult> = results.into_iter().cloned().collect();
    let results = &results[..];
    let engines: BTreeSet<&str> = results.iter().map(|r| r.engine.as_str()).collect();
    let (synthetic, others): (Vec<&CaseResult>, Vec<&CaseResult>) =
        results.iter().partition(|r| r.size.is_some());
    let (photos, real): (Vec<&CaseResult>, Vec<&CaseResult>) =
        others.into_iter().partition(|r| photographed(r));
    let (tilted, photos): (Vec<&CaseResult>, Vec<&CaseResult>) =
        photos.into_iter().partition(|r| r.category == TILTED);
    let cases: BTreeSet<&str> = synthetic.iter().map(|r| r.case.as_str()).collect();
    let mut out = String::from("# Benchmark di vettorizzazione\n\n");
    let _ = writeln!(
        out,
        "- Modalità: {}\n- Casi sintetici: {}\n- Motori: {}\n- Tempo: mediana di {repeats} esecuzioni, un motore alla volta\n\nSalvo indicazione contraria i valori sono medie sui casi. Più basso è meglio, tranne SSIM. Le definizioni sono in `bench/README.md`.\n",
        if quick { "ridotta" } else { "completa" },
        cases.len(),
        engines.iter().copied().collect::<Vec<_>>().join(", "),
    );

    let failures: Vec<_> = all.iter().filter(|r| r.error.is_some()).collect();
    if !failures.is_empty() {
        let _ = writeln!(out, "## Conversioni fallite\n\nEscluse dalle medie.\n");
        for r in failures {
            let error = r.error.as_deref().unwrap_or_default();
            let _ = writeln!(out, "- {} · {}: {error}", r.engine, r.case);
        }
        out.push('\n');
    }

    out.push_str("## Insieme sintetico\n\n");
    let of = |engine: &str| -> Vec<&CaseResult> {
        let cases = synthetic.iter().copied();
        cases.filter(|r| r.engine == engine).collect()
    };
    // Il motore per le foto non ha altri casi.
    let engines: BTreeSet<&str> = engines
        .into_iter()
        .filter(|e| synthetic.iter().any(|r| r.engine == *e))
        .collect();
    let overall: Vec<_> = engines.iter().map(|e| ((*e).to_owned(), of(e))).collect();
    table(&mut out, &overall);
    if let Some(engine) = engines.first() {
        let nodes = average(of(engine).into_iter(), |q| q.reference_nodes);
        let _ = writeln!(
            out,
            "Gli SVG originali hanno in media {} nodi.\n",
            number(nodes, 0)
        );
    }

    let categories: BTreeSet<&str> = synthetic.iter().map(|r| r.category.as_str()).collect();
    for engine in &engines {
        let _ = writeln!(out, "### {engine}\n\nPer variante di ingresso:\n");
        let groups: Vec<_> = Variant::ALL
            .iter()
            .map(|v| {
                let name = v.name();
                let cases = of(engine)
                    .into_iter()
                    .filter(|r| r.variant == name)
                    .collect();
                (name, cases)
            })
            .collect();
        table(&mut out, &groups);
        out.push_str("Per dimensione:\n\n");
        let groups: Vec<_> = SIZES
            .iter()
            .map(|&s| {
                (
                    format!("{s} px"),
                    of(engine)
                        .into_iter()
                        .filter(|r| r.size == Some(s))
                        .collect(),
                )
            })
            .collect();
        table(&mut out, &groups);
        out.push_str("Per categoria:\n\n");
        let groups: Vec<_> = categories
            .iter()
            .map(|c| {
                (
                    (*c).to_owned(),
                    of(engine)
                        .into_iter()
                        .filter(|r| r.category == *c)
                        .collect(),
                )
            })
            .collect();
        table(&mut out, &groups);
        worst(&mut out, of(engine));
    }

    if !photos.is_empty() {
        out.push_str("## Finte foto di disegni su carta\n\nIl riferimento è il disegno su bianco, senza luce, grana né tavolo.\n\n");
        let used: BTreeSet<&str> = photos.iter().map(|r| r.engine.as_str()).collect();
        let average = used.iter().map(|e| {
            let cases = photos.iter().copied().filter(|r| r.engine == *e);
            ((*e).to_owned(), cases.collect())
        });
        let single = photos
            .iter()
            .map(|r| (format!("{} · {}", r.case, r.engine), vec![*r]));
        table(&mut out, &average.chain(single).collect::<Vec<_>>());
    }

    if !tilted.is_empty() {
        out.push_str("## Finte foto di sbieco\n\nRaddrizzate con gli angoli giusti, poi convertite. La seconda riga è la media delle stesse scene fotografate dritte.\n\n");
        let straight = photos.iter().copied();
        let straight = straight.filter(|r| r.engine == tilted[0].engine);
        let mut groups = vec![
            ("media di sbieco".to_owned(), tilted.clone()),
            ("media dritte".to_owned(), straight.collect()),
        ];
        groups.extend(tilted.iter().map(|r| (r.case.clone(), vec![*r])));
        table(&mut out, &groups);
    }

    if !plotted.is_empty() {
        plots(&mut out, &plotted);
    }

    if !real.is_empty() {
        out.push_str("## Immagini reali\n\nManca un SVG originale: niente distanza dei contorni. ΔE e SSIM si riferiscono all'immagine di ingresso, artefatti JPEG compresi.\n\n");
        let groups: Vec<_> = real
            .iter()
            .map(|r| (format!("{} · {}", r.image, r.engine), vec![*r]))
            .collect();
        table(&mut out, &groups);
    }

    resources(&mut out, results, &engines);
    paired(&mut out, results, &engines);
    precision(&mut out)?;
    Ok(out)
}

/// Disegni a sole linee, in millimetri.
fn plots(out: &mut String, cases: &[&CaseResult]) {
    out.push_str("## Disegni per plotter\n\nSole linee, su 200 mm di larghezza con una penna da 0,5 mm. Le distanze sono dalle linee centrali e dai contorni originali, in mm; tra parentesi la parte oltre 0,5 mm. Linee e segmenti dell'originale tra parentesi.\n\n| | Linee perse | Linee spurie | Lunghezza % | Linee | Segmenti | Retino, m (fuori %) | Tempo, ms |\n| --- | --: | --: | --: | --: | --: | --: | --: |\n");
    let mut line = |label: &str, cases: &[&CaseResult]| {
        let avg = |f: fn(&PlotQuality) -> Option<f64>| {
            let values: Vec<f64> = cases.iter().filter_map(|c| f(c.plot.as_ref()?)).collect();
            mean(&values)
        };
        let mut times: Vec<f64> = cases.iter().filter_map(|c| c.time_ms).collect();
        let _ = writeln!(
            out,
            "| {label} | {}{} | {}{} | {} | {} ({}) | {} ({}) | {}{} | {} |",
            number(avg(|q| q.missing_mean), 3),
            percent(avg(|q| q.missing_share)),
            number(avg(|q| q.spurious_mean), 3),
            percent(avg(|q| q.spurious_share)),
            number(avg(|q| Some(q.length_ratio * 100.0)), 1),
            number(avg(|q| Some(q.strokes)), 0),
            number(avg(|q| Some(q.reference_strokes)), 0),
            number(avg(|q| Some(q.segments)), 0),
            number(avg(|q| Some(q.reference_segments)), 0),
            number(avg(|q| q.hatch.map(|v| v / 1e3)), 2),
            percent(avg(|q| q.hatch_outside)),
            number(percentile(&mut times, 0.5), 0),
        );
    };
    let engines: BTreeSet<&str> = cases.iter().map(|r| r.engine.as_str()).collect();
    for engine in engines {
        let own: Vec<&CaseResult> = cases
            .iter()
            .copied()
            .filter(|r| r.engine == engine)
            .collect();
        line(&format!("**{engine}**"), &own);
        for case in own {
            line(&case.case, &[case]);
        }
    }
    out.push('\n');
}

fn worst(out: &mut String, mut cases: Vec<&CaseResult>) {
    let key = |r: &CaseResult| r.quality.as_ref().map_or(0.0, |q| q.delta_e_mean);
    cases.retain(|r| r.quality.is_some());
    cases.sort_by(|a, b| key(b).total_cmp(&key(a)));
    cases.truncate(5);
    if cases.is_empty() {
        return;
    }
    out.push_str("Casi peggiori per ΔE medio:\n\n");
    let groups: Vec<_> = cases
        .into_iter()
        .map(|r| (r.case.clone(), vec![r]))
        .collect();
    table(out, &groups);
}

/// Categoria delle finte foto.
const PHOTO: &str = "foto";

fn photographed(r: &CaseResult) -> bool {
    r.category == PHOTO || r.category == TILTED
}

fn resources(out: &mut String, results: &[CaseResult], engines: &BTreeSet<&str>) {
    out.push_str("## Tempo e memoria\n\nDipendono dalla macchina: confrontare solo valori della stessa esecuzione.\n\n| Motore | Ingresso | Tempo mediano, ms | Tempo massimo, ms | Picco di memoria massimo, MiB |\n| --- | --- | --: | --: | --: |\n");
    for engine in engines {
        for size in SIZES.iter().map(|&s| Some(s)).chain([None]) {
            let cases = || {
                results
                    .iter()
                    .filter(move |r| r.engine == *engine && r.size == size && !photographed(r))
            };
            let mut times: Vec<f64> = cases().filter_map(|r| r.time_ms).collect();
            if times.is_empty() {
                continue;
            }
            let label = size.map_or("reali".to_owned(), |s| format!("{s} px"));
            let _ = writeln!(
                out,
                "| {engine} | {label} | {} | {} | {} |",
                number(percentile(&mut times, 0.5), 1),
                number(percentile(&mut times, 1.0), 1),
                number(cases().filter_map(|r| r.peak_mib).reduce(f64::max), 1),
            );
        }
    }
    out.push('\n');
}

/// I motori esterni coprono di solito pochi casi: si confrontano solo quelli.
fn paired(out: &mut String, results: &[CaseResult], engines: &BTreeSet<&str>) {
    let external: Vec<&str> = engines
        .iter()
        .copied()
        .filter(|e| !svi_cli::Engine::named(e))
        .collect();
    for name in external {
        let covered: BTreeSet<&str> = results
            .iter()
            .filter(|r| r.engine == name && r.quality.is_some())
            .map(|r| r.case.as_str())
            .collect();
        let _ = writeln!(
            out,
            "## Confronto con {name}\n\nSolo i casi disponibili per {name}.\n"
        );
        let groups: Vec<_> = engines
            .iter()
            .map(|e| {
                let cases = results
                    .iter()
                    .filter(|r| r.engine == *e && covered.contains(r.case.as_str()))
                    .collect();
                ((*e).to_owned(), cases)
            })
            .collect();
        table(out, &groups);
    }
}

fn precision(out: &mut String) -> Result<()> {
    out.push_str("## Precisione della distanza dei contorni\n\nCerchio di raggio 45,2 px traslato di una quantità nota, confrontato con sé stesso.\n\n| Traslazione, px | Distanza media attesa | Misurata |\n| --: | --: | --: |\n");
    for c in contour::calibrate()? {
        let _ = writeln!(
            out,
            "| {} | {} | {} |",
            number(Some(c.shift), 2),
            number(Some(c.expected), 3),
            number(Some(c.measured), 3)
        );
    }
    Ok(())
}

/// Differenze di qualità oltre la tolleranza relativa, sui casi in comune.
/// Tempo e memoria sono ignorati. È un errore se non ci sono casi in comune.
pub fn differences(
    baseline: &[CaseResult],
    current: &[CaseResult],
    tolerance: f64,
) -> Result<Vec<String>> {
    let index: BTreeMap<_, _> = baseline.iter().map(|r| ((&r.engine, &r.case), r)).collect();
    let mut common = 0;
    let mut out = Vec::new();
    for new in current {
        let Some(old) = index.get(&(&new.engine, &new.case)) else {
            continue;
        };
        common += 1;
        let label = format!("{} · {}", new.engine, new.case);
        let values = |r: &CaseResult| -> Option<Vec<(&'static str, Option<f64>)>> {
            let plot = r.plot.as_ref().map(|q| q.fields().to_vec());
            r.quality.as_ref().map(|q| q.fields().to_vec()).or(plot)
        };
        match (values(old), values(new)) {
            (Some(old), Some(new)) => {
                for ((name, a), (_, b)) in old.into_iter().zip(new) {
                    let same = match (a, b) {
                        (Some(a), Some(b)) => (a - b).abs() <= tolerance * a.abs().max(0.1),
                        (a, b) => a == b,
                    };
                    if !same {
                        out.push(format!(
                            "{label}: {name} {} → {}",
                            number(a, 4),
                            number(b, 4)
                        ));
                    }
                }
            }
            (None, None) => {}
            _ => out.push(format!("{label}: cambia l'esito della conversione")),
        }
    }
    if common == 0 {
        return Err("nessun caso in comune con la linea di base".into());
    }
    Ok(out)
}
