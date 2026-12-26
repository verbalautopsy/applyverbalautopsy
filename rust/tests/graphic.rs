//! Snapshots of version 2's standard graphic: whole figures, kept as files, for fixed inputs
//! (three methods drawn together, and six as small multiples).
//!
//! Any change to the drawing changes these bytes. After a deliberate change, look at the new
//! figures, then write them again:
//! `AVA_GOLDEN=write cargo test -p applyverbalautopsy --test graphic`, and say why in the commit.
//! The package version is masked, so a new version does not change the snapshots.

use std::path::PathBuf;

use applyverbalautopsy::metrics::{
    Axes, CurvePoint, GraphicOptions, MethodFigure, SCALES, Thresholds, graphic, summarise,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn method(name: &str, splits: &[(f64, f64, f64)], curve_base: f64) -> MethodFigure {
    let axes: Vec<Axes> = splits.iter().map(|&(i, p, r)| Axes { i, p, r }).collect();
    let summary = summarise(&axes, 0.25, 0.95, &Thresholds::default()).unwrap();
    let curve = |base: f64, slope: f64| -> Vec<CurvePoint> {
        SCALES
            .iter()
            .enumerate()
            .map(|(k, &m)| {
                let v = base + slope * k as f64;
                CurvePoint {
                    m,
                    value: v,
                    interval: Some((v - 0.04, v + 0.04)),
                }
            })
            .collect()
    };
    MethodFigure {
        name: name.to_owned(),
        summary,
        any_mix: curve(curve_base, 0.03),
        realistic: curve(curve_base - 0.05, -0.04),
        pi0_labels: vec!["GHE 2021, made up".to_owned(); splits.len()],
        reference_labels: Vec::new(),
        kappa: Some(30.0),
        checksums: (0..splits.len()).map(|k| format!("{k:064x}")).collect(),
    }
}

fn three() -> Vec<MethodFigure> {
    vec![
        method(
            "Method A",
            &[(0.48, 0.30, 0.20), (0.50, 0.32, 0.24), (0.46, 0.28, 0.22)],
            0.40,
        ),
        method(
            "Method B, ü & <b>",
            &[(0.44, 0.12, 0.30), (0.42, 0.16, 0.28), (0.46, 0.14, 0.26)],
            0.30,
        ),
        method(
            "Method C",
            &[(0.57, 0.35, -0.05), (0.55, 0.33, -0.02), (0.59, 0.37, 0.01)],
            0.20,
        ),
    ]
}

fn check(name: &str, svg: &str) {
    let masked = svg.replace(VERSION, "{version}");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    if std::env::var("AVA_GOLDEN").as_deref() == Ok("write") {
        std::fs::write(&path, &masked).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; write it with AVA_GOLDEN=write", path.display()));
    assert!(
        masked == want,
        "{name} differs from its snapshot; look at the new figure, then write it again"
    );
}

#[test]
fn together() {
    check(
        "graphic-together.svg",
        &graphic(&three(), &GraphicOptions::default()).unwrap(),
    );
}

#[test]
fn small_multiples() {
    let mut six = three();
    six.extend(three());
    for (k, m) in six.iter_mut().enumerate() {
        m.name = format!("Method {}", k + 1);
    }
    check(
        "graphic-multiples.svg",
        &graphic(&six, &GraphicOptions::default()).unwrap(),
    );
}
