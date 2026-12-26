//! Version 2's standard graphic, drawn as SVG text. The method is described in the README of the
//! Python reference implementation (`reference/ava-metrics` in the source repository).
//!
//! The graphic has two panels. The gain triangle shows I, P and R with the bands and each
//! method's intervals. Gain by population size shows the curves at any CSMF and at realistic
//! CSMFs. The figure also holds a table of the numbers and its provenance.
//!
//! Up to three methods are drawn together, each in its own colour and marker shape. When marks
//! overlap, the colours stay distinct for colour-blind readers only up to three methods, and the
//! shapes tell the methods apart in greyscale and in print. More methods, or fewer on request,
//! are drawn as small multiples: one triangle per method, on a shared scale.
//!
//! The table under the panels is the legend and the figure's table view. It holds every number
//! the marks show, with its interval.
//!
//! The same input gives the same bytes. Marks carry `data-` attributes with the values they stand
//! for, so tests read the figure back.

use sha2::{Digest, Sha256};

use super::axes::{Summary, Thresholds, round3};
use super::compare::corrected_interval;
use super::design::Size;
use super::error::{Result, value_error};
use super::joint::Curve;
use super::score::PACKAGE_VERSION;
use super::score2::{METRIC_SET_2, ScoreResultV2};
use super::special::mean;

/// The most methods drawn together in one triangle.
pub const MAX_OVERLAY: usize = 3;

/// The methods' colours, in order: the first three colours of a validated categorical palette.
pub const COLOURS: [&str; MAX_OVERLAY] = ["#257de0", "#f47230", "#00b894"];

const INK: &str = "#191919";
const INK2: &str = "#666666";
const GRID: &str = "#e7e7e7";
const AXIS: &str = "#c2c2c2";
const NONE_WASH: &str = "#efefef";
const SURFACE: &str = "#ffffff";
const FONT: &str = "system-ui, -apple-system, 'Segoe UI', Helvetica, Arial, sans-serif";
const WIDTH: f64 = 960.0;
const NAME_CHARS: usize = 28;

/// The directions of the axes I (top), P (lower left) and R (lower right).
const DIRS: [(f64, f64); 3] = [
    (0.0, -1.0),
    (-0.866_025_403_784_438_6, 0.5),
    (0.866_025_403_784_438_6, 0.5),
];
const AXIS_NAMES: [&str; 3] = ["I", "P", "R"];
const AXIS_TITLES: [&str; 3] = [
    "individual",
    "population, any CSMF",
    "population, realistic CSMFs",
];

/// One point of a curve summarised over splits.
#[derive(Debug, Clone, PartialEq)]
pub struct CurvePoint {
    /// The scale.
    pub m: Size,
    /// The mean over splits.
    pub value: f64,
    /// The interval's ends (none for a single split).
    pub interval: Option<(f64, f64)>,
}

/// One method as the graphic draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct MethodFigure {
    /// The method's name.
    pub name: String,
    /// Its axes summarised over splits.
    pub summary: Summary,
    /// The curve at any CSMF, JG(m), over splits (empty when version 1's record was not chosen).
    pub any_mix: Vec<CurvePoint>,
    /// The realistic curve JG_R(m) over splits (empty when it was not chosen).
    pub realistic: Vec<CurvePoint>,
    /// π₀'s labels, one per split. The label is drawn once when they agree.
    pub pi0_labels: Vec<String>,
    /// The label of the reference R is measured against, one per split, when one was given in
    /// place of the best answer that uses no information about the deaths (empty for version
    /// 2's R).
    pub reference_labels: Vec<String>,
    /// The concentration κ.
    pub kappa: Option<f64>,
    /// The data checksum of each split.
    pub checksums: Vec<String>,
}

/// How the methods are laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// Methods drawn together up to [`MAX_OVERLAY`], and as small multiples beyond that.
    #[default]
    Auto,
    /// All methods drawn together (at most [`MAX_OVERLAY`]).
    Together,
    /// One triangle per method.
    SmallMultiples,
}

/// The graphic's options.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphicOptions {
    /// The layout.
    pub layout: Layout,
    /// A title. The default is "Gain on three axes".
    pub title: Option<String>,
}

/// One curve summarised over splits, scale by scale: the mean and the corrected interval (Nadeau
/// and Bengio) of the per-split values. Every curve must have the same scales.
pub fn summarise_curves(
    curves: &[&Curve],
    test_fraction: f64,
    level: f64,
) -> Result<Vec<CurvePoint>> {
    let Some(first) = curves.first() else {
        return Ok(Vec::new());
    };
    let scales: Vec<Size> = first.scales.iter().map(|s| s.m).collect();
    if curves
        .iter()
        .any(|c| c.scales.iter().map(|s| s.m).ne(scales.iter().copied()))
    {
        return Err(value_error("the curves", "must have the same scales"));
    }
    let mut out = Vec::with_capacity(scales.len());
    for (k, &m) in scales.iter().enumerate() {
        let values: Vec<f64> = curves.iter().map(|c| c.scales[k].gain).collect();
        let interval = if values.len() > 1 {
            let c = corrected_interval(&values, test_fraction, level)?;
            Some((c.lo, c.hi))
        } else {
            None
        };
        out.push(CurvePoint {
            m,
            value: mean(&values),
            interval,
        });
    }
    Ok(out)
}

/// One method's results over splits (each with its axes) made ready for the graphic.
pub fn method_figure(
    name: &str,
    results: &[ScoreResultV2],
    test_fraction: f64,
    level: f64,
    thresholds: &Thresholds,
) -> Result<MethodFigure> {
    let summary = super::score2::summarise_results(results, test_fraction, level, thresholds)?;
    let any: Vec<&Curve> = results
        .iter()
        .filter_map(|r| r.version1.as_ref().map(|v| &v.curve))
        .collect();
    let real: Vec<&Curve> = results
        .iter()
        .filter_map(|r| r.realistic_curve.as_ref())
        .collect();
    let all_or_none = |n: usize| n == 0 || n == results.len();
    if !all_or_none(any.len()) || !all_or_none(real.len()) {
        return Err(value_error(
            "the results",
            "must all hold the same parts (each curve in every split or in none)",
        ));
    }
    let reference_labels: Vec<String> = results
        .iter()
        .filter_map(|r| r.reference.as_ref().map(|x| x.label.clone()))
        .collect();
    if !all_or_none(reference_labels.len()) {
        return Err(value_error(
            "the results",
            "must all have R against the same kind of reference (a given one in every split or \
             in none)",
        ));
    }
    Ok(MethodFigure {
        name: name.to_owned(),
        summary,
        any_mix: summarise_curves(&any, test_fraction, level)?,
        realistic: summarise_curves(&real, test_fraction, level)?,
        pi0_labels: results
            .iter()
            .filter_map(|r| r.centre.as_ref().map(|c| c.label.clone()))
            .collect(),
        reference_labels,
        kappa: results.iter().find_map(|r| r.kappa),
        checksums: results.iter().map(|r| r.checksum.clone()).collect(),
    })
}

/// XML text: `&`, `<`, `>`, `"` and `'` escaped.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

/// A name cut to [`NAME_CHARS`] characters, with an ellipsis when cut.
fn short(name: &str) -> String {
    if name.chars().count() <= NAME_CHARS {
        name.to_owned()
    } else {
        let cut: String = name.chars().take(NAME_CHARS - 1).collect();
        format!("{cut}…")
    }
}

/// A value at the report's precision, with a true minus sign.
fn num(x: f64) -> String {
    if !x.is_finite() {
        return "n/a".into();
    }
    let r = round3(x);
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r:.3}").replace('-', "\u{2212}")
}

/// A tick value at two decimals, with a true minus sign.
fn num2(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r:.2}").replace('-', "\u{2212}")
}

/// A coordinate.
fn c(x: f64) -> String {
    let v = (x * 100.0).round() / 100.0;
    let v = if v == 0.0 { 0.0 } else { v };
    format!("{v}")
}

/// A marker of one shape at the origin: filled (with a surface ring) or hollow.
fn marker(shape: usize, colour: &str, filled: bool) -> String {
    let (fill, stroke) = if filled {
        (colour, SURFACE)
    } else {
        (SURFACE, colour)
    };
    let style = format!(r#"fill="{fill}" stroke="{stroke}" stroke-width="2" paint-order="stroke""#);
    match shape % 3 {
        0 => format!(r#"<circle r="4.5" {style}/>"#),
        1 => format!(r#"<rect x="-4" y="-4" width="8" height="8" rx="1" {style}/>"#),
        _ => format!(r#"<polygon points="0,-5.5 5.5,0 0,5.5 -5.5,0" {style}/>"#),
    }
}

fn text(x: f64, y: f64, size: f64, fill: &str, anchor: &str, body: &str) -> String {
    format!(
        r#"<text x="{}" y="{}" font-size="{size}" fill="{fill}" text-anchor="{anchor}">{body}</text>"#,
        c(x),
        c(y)
    )
}

/// The radial scale's end: the smallest of 0.25, 0.5, 0.75 and 1 that holds every value drawn.
fn radial_max(values: &[f64]) -> f64 {
    let top = values
        .iter()
        .filter(|v| v.is_finite())
        .fold(0.0f64, |a, &b| a.max(b));
    [0.25, 0.5, 0.75, 1.0]
        .into_iter()
        .find(|&m| top <= m + 1e-12)
        .unwrap_or(1.0)
}

/// Where a value sits on an axis of a triangle with centre `centre` and radius `radius`: values
/// below 0 at the centre, values above `max` at the rim.
pub(crate) fn triangle_point(
    centre: (f64, f64),
    radius: f64,
    axis: usize,
    value: f64,
    max: f64,
) -> (f64, f64) {
    let t = (value.max(0.0) / max).min(1.0);
    (
        centre.0 + DIRS[axis].0 * radius * t,
        centre.1 + DIRS[axis].1 * radius * t,
    )
}

fn polygon(points: &[(f64, f64)]) -> String {
    points
        .iter()
        .map(|(x, y)| format!("{},{}", c(*x), c(*y)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The triangle's frame: grid, spokes, bands, tick and axis labels.
fn triangle_frame(
    out: &mut String,
    centre: (f64, f64),
    radius: f64,
    max: f64,
    t: &Thresholds,
    (ticks_on, band_labels, titles): (bool, bool, bool),
) {
    let ticks: Vec<f64> = (1..=4)
        .map(|k| f64::from(k) * 0.25)
        .filter(|v| *v <= max + 1e-12)
        .collect();
    let lower: Vec<(f64, f64)> = (0..3)
        .map(|k| triangle_point(centre, radius, k, t.lower[k], max))
        .collect();
    let upper: Vec<(f64, f64)> = (0..3)
        .map(|k| triangle_point(centre, radius, k, t.upper[k], max))
        .collect();
    // The "none" band: inside the lower thresholds.
    out.push_str(&format!(
        r#"<polygon class="band-none" points="{}" fill="{NONE_WASH}" stroke="none"/>"#,
        polygon(&lower)
    ));
    for v in &ticks {
        let pts: Vec<(f64, f64)> = (0..3)
            .map(|k| triangle_point(centre, radius, k, *v, max))
            .collect();
        out.push_str(&format!(
            r#"<polygon points="{}" fill="none" stroke="{GRID}" stroke-width="1"/>"#,
            polygon(&pts)
        ));
    }
    for k in 0..3 {
        let (x, y) = triangle_point(centre, radius, k, max, max);
        out.push_str(&format!(
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{AXIS}" stroke-width="1"/>"#,
            c(centre.0),
            c(centre.1),
            c(x),
            c(y)
        ));
    }
    // The "good" band begins at the upper thresholds: a dashed reference line.
    out.push_str(&format!(
        r#"<polygon class="band-good" points="{}" fill="none" stroke="{INK2}" stroke-width="1.5" stroke-dasharray="6 4"/>"#,
        polygon(&upper)
    ));
    if ticks_on {
        for v in &ticks {
            let (x, y) = triangle_point(centre, radius, 0, *v, max);
            out.push_str(&text(x - 12.0, y + 4.0, 10.0, INK2, "end", &num2(*v)));
        }
    }
    if band_labels {
        let (gx, gy) = upper[0];
        out.push_str(&text(gx + 12.0, gy + 4.0, 10.0, INK2, "start", "good"));
        let (nx, ny) = lower[0];
        out.push_str(&text(nx + 12.0, ny + 4.0, 10.0, INK2, "start", "none"));
    }
    if titles {
        let (x, y) = triangle_point(centre, radius, 0, max, max);
        out.push_str(&format!(
            r#"<text x="{}" y="{}" font-size="12" fill="{INK}" text-anchor="middle"><tspan font-weight="600">I</tspan> {}</text>"#,
            c(x),
            c(y - 12.0),
            AXIS_TITLES[0]
        ));
        for k in 1..3 {
            let (x, y) = triangle_point(centre, radius, k, max, max);
            out.push_str(&format!(
                r#"<text x="{}" y="{}" font-size="12" fill="{INK}" text-anchor="middle"><tspan font-weight="600">{}</tspan> {}</text>"#,
                c(x),
                c(y + 22.0),
                AXIS_NAMES[k],
                AXIS_TITLES[k]
            ));
        }
    }
}

/// One method's triangle, whiskers and markers.
#[allow(clippy::too_many_arguments)]
fn triangle_method(
    out: &mut String,
    centre: (f64, f64),
    radius: f64,
    max: f64,
    (k, slot, n): (usize, usize, usize),
    colour: &str,
    m: &MethodFigure,
    mut below: Option<&mut Vec<(usize, String)>>,
) {
    let s = &m.summary;
    let axes = [&s.i, &s.p, &s.r];
    let pts: Vec<(f64, f64)> = (0..3)
        .map(|a| triangle_point(centre, radius, a, axes[a].value, max))
        .collect();
    out.push_str(&format!(
        r#"<g class="method" data-method="{k}"><title>{}</title>"#,
        esc(&m.name)
    ));
    out.push_str(&format!(
        r#"<polygon points="{}" fill="{colour}" fill-opacity="0.1" stroke="{colour}" stroke-width="2" stroke-linejoin="round"/>"#,
        polygon(&pts)
    ));
    // Whiskers along each axis, set side by side so methods do not hide one another.
    let offset = (slot as f64 - (n as f64 - 1.0) / 2.0) * 5.0;
    for (a, axis) in axes.iter().enumerate() {
        let Some(iv) = &axis.interval else { continue };
        let (x0, y0) = triangle_point(centre, radius, a, iv.lo, max);
        let (x1, y1) = triangle_point(centre, radius, a, iv.hi, max);
        let (px, py) = (-DIRS[a].1, DIRS[a].0);
        let (ox, oy) = (px * offset, py * offset);
        out.push_str(&format!(
            r#"<path class="whisker" data-axis="{}" data-lo="{:.6}" data-hi="{:.6}" d="M{},{}L{},{}M{},{}L{},{}M{},{}L{},{}" stroke="{colour}" stroke-width="1.5" fill="none"/>"#,
            AXIS_NAMES[a],
            iv.lo,
            iv.hi,
            c(x0 + ox),
            c(y0 + oy),
            c(x1 + ox),
            c(y1 + oy),
            c(x0 + ox - px * 3.0),
            c(y0 + oy - py * 3.0),
            c(x0 + ox + px * 3.0),
            c(y0 + oy + py * 3.0),
            c(x1 + ox - px * 3.0),
            c(y1 + oy - py * 3.0),
            c(x1 + ox + px * 3.0),
            c(y1 + oy + py * 3.0),
        ));
    }
    for (a, axis) in axes.iter().enumerate() {
        let (x, y) = pts[a];
        let negative = axis.value < 0.0;
        out.push_str(&format!(
            r#"<g class="vertex" data-axis="{}" data-value="{:.6}" transform="translate({},{})">{}</g>"#,
            AXIS_NAMES[a],
            axis.value,
            c(x),
            c(y),
            marker(slot, colour, !negative)
        ));
        if negative {
            // Drawn at the centre, hollow; its value is listed under the triangle (with the
            // method's marker) or under the method's name.
            if let Some(list) = below.as_deref_mut() {
                list.push((slot, format!("{} {}", AXIS_NAMES[a], num(axis.value))));
            }
        }
    }
    out.push_str("</g>");
}

/// The key under the triangle: the bands, and the values below 0 (drawn at the centre) with
/// their methods' markers.
fn band_key(out: &mut String, x: f64, y: f64, below: &[(usize, String)]) {
    out.push_str(&format!(
        r#"<rect x="{}" y="{}" width="14" height="10" fill="{NONE_WASH}"/>"#,
        c(x),
        c(y - 9.0)
    ));
    out.push_str(&text(x + 20.0, y, 10.0, INK2, "start", "none band"));
    out.push_str(&format!(
        r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{INK2}" stroke-width="1.5" stroke-dasharray="6 4"/>"#,
        c(x + 100.0),
        c(y - 4.0),
        c(x + 122.0),
        c(y - 4.0)
    ));
    out.push_str(&text(
        x + 128.0,
        y,
        10.0,
        INK2,
        "start",
        "good band from here outwards",
    ));
    if below.is_empty() {
        return;
    }
    let y = y + 20.0;
    out.push_str(&text(
        x,
        y,
        10.0,
        INK2,
        "start",
        "Below 0, drawn at the centre:",
    ));
    for (k, (slot, label)) in below.iter().enumerate() {
        let (row, col) = (k / 3, k % 3);
        let ex = x + 150.0 + 95.0 * col as f64;
        let ey = y + 16.0 * row as f64;
        out.push_str(&format!(
            r#"<g class="below" transform="translate({},{})">{}</g>"#,
            c(ex),
            c(ey - 4.0),
            marker(*slot, COLOURS[*slot % COLOURS.len()], false)
        ));
        out.push_str(&text(ex + 9.0, ey, 10.0, INK2, "start", label));
    }
}

/// A method's values below 0, as printed under its name.
fn below_zero(m: &MethodFigure) -> Option<String> {
    let s = &m.summary;
    let list: Vec<String> = [&s.i, &s.p, &s.r]
        .iter()
        .zip(AXIS_NAMES)
        .filter(|(a, _)| a.value < 0.0)
        .map(|(a, name)| format!("{name} {}", num(a.value)))
        .collect();
    (!list.is_empty()).then(|| format!("below 0: {}", list.join(", ")))
}

/// The scales drawn in panel 2: every method's, smallest first, the whole population last.
fn curve_scales(methods: &[&MethodFigure]) -> Vec<Size> {
    let mut scales: Vec<Size> = Vec::new();
    for m in methods {
        for p in m.any_mix.iter().chain(&m.realistic) {
            if !scales.contains(&p.m) {
                scales.push(p.m);
            }
        }
    }
    scales.sort_by_key(|s| match s {
        Size::Deaths(n) => (0, *n),
        Size::Whole => (1, 0),
    });
    scales
}

fn scale_label(m: Size) -> String {
    match m {
        Size::Whole => "whole".into(),
        Size::Deaths(n) => {
            let s = n.to_string();
            let mut out = String::new();
            for (i, ch) in s.chars().enumerate() {
                if i > 0 && (s.len() - i) % 3 == 0 {
                    out.push(',');
                }
                out.push(ch);
            }
            out
        }
    }
}

/// Panel 2's vertical range and tick step.
fn y_range(values: &[f64]) -> (f64, f64, f64) {
    let lo = values
        .iter()
        .filter(|v| v.is_finite())
        .fold(0.0f64, |a, &b| a.min(b));
    let hi = values
        .iter()
        .filter(|v| v.is_finite())
        .fold(0.0f64, |a, &b| a.max(b));
    let step = if hi - lo > 0.6 { 0.25 } else { 0.1 };
    let lo = (lo / step - 1e-9).floor() * step;
    let mut hi = (hi / step + 1e-9).ceil() * step;
    if hi <= lo {
        hi = lo + step;
    }
    (lo, hi, step)
}

/// Where panel 2 puts a point.
pub(crate) struct CurvePanel {
    pub(crate) left: f64,
    pub(crate) right: f64,
    pub(crate) top: f64,
    pub(crate) bottom: f64,
    pub(crate) lo: f64,
    pub(crate) hi: f64,
    pub(crate) scales: Vec<Size>,
}

impl CurvePanel {
    pub(crate) fn x(&self, m: Size) -> f64 {
        let k = self.scales.iter().position(|s| *s == m).unwrap_or(0) as f64;
        let n = self.scales.len().max(2) as f64 - 1.0;
        self.left + 24.0 + (self.right - self.left - 48.0) * k / n
    }

    pub(crate) fn y(&self, v: f64) -> f64 {
        self.bottom - (self.bottom - self.top) * (v - self.lo) / (self.hi - self.lo)
    }
}

fn curve_panel(out: &mut String, methods: &[&MethodFigure], p: &CurvePanel, step: f64) {
    out.push_str(&text(
        p.left,
        p.top - 30.0,
        13.0,
        INK,
        "start",
        "Gain by population size",
    ));
    // Key: solid for any mix, dashed for the realistic mix.
    let ky = p.top - 12.0;
    out.push_str(&format!(
        r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{INK2}" stroke-width="2"/>"#,
        c(p.left),
        c(ky),
        c(p.left + 22.0),
        c(ky)
    ));
    out.push_str(&text(
        p.left + 28.0,
        ky + 4.0,
        11.0,
        INK2,
        "start",
        "any CSMF",
    ));
    out.push_str(&format!(
        r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{INK2}" stroke-width="2" stroke-dasharray="6 4"/>"#,
        c(p.left + 120.0),
        c(ky),
        c(p.left + 142.0),
        c(ky)
    ));
    out.push_str(&text(
        p.left + 148.0,
        ky + 4.0,
        11.0,
        INK2,
        "start",
        "realistic CSMFs (π₀)",
    ));
    let ticks = ((p.hi - p.lo) / step).round() as usize;
    for i in 0..=ticks {
        let v = p.lo + step * i as f64;
        let y = p.y(v);
        let stroke = if v.abs() < 1e-9 { AXIS } else { GRID };
        out.push_str(&format!(
            r#"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="{stroke}" stroke-width="1"/>"#,
            c(p.left),
            c(y),
            c(p.right),
            c(y)
        ));
        out.push_str(&text(p.left - 6.0, y + 4.0, 10.0, INK2, "end", &num2(v)));
    }
    for &m in &p.scales {
        out.push_str(&text(
            p.x(m),
            p.bottom + 16.0,
            10.0,
            INK2,
            "middle",
            &scale_label(m),
        ));
    }
    out.push_str(&text(
        (p.left + p.right) / 2.0,
        p.bottom + 32.0,
        11.0,
        INK2,
        "middle",
        "deaths in the population",
    ));
    let n = methods.len();
    for (k, m) in methods.iter().enumerate() {
        let colour = COLOURS[k % COLOURS.len()];
        for (kind, points, dashed) in [
            ("any", &m.any_mix, false),
            ("realistic", &m.realistic, true),
        ] {
            if points.is_empty() {
                continue;
            }
            let dx = (k as f64 - (n as f64 - 1.0) / 2.0) * 4.0 + if dashed { 2.0 } else { -2.0 };
            let path: Vec<String> = points
                .iter()
                .enumerate()
                .map(|(i, q)| {
                    format!(
                        "{}{},{}",
                        if i == 0 { "M" } else { "L" },
                        c(p.x(q.m) + dx),
                        c(p.y(q.value))
                    )
                })
                .collect();
            let dash = if dashed {
                r#" stroke-dasharray="6 4""#
            } else {
                ""
            };
            out.push_str(&format!(
                r#"<g class="curve" data-method="{k}" data-curve="{kind}"><path d="{}" fill="none" stroke="{colour}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"{dash}/>"#,
                path.join("")
            ));
            for q in points.iter() {
                let x = p.x(q.m) + dx;
                if let Some((lo, hi)) = q.interval {
                    out.push_str(&format!(
                        r#"<path d="M{},{}L{},{}M{},{}L{},{}M{},{}L{},{}" stroke="{colour}" stroke-width="1.5" fill="none"/>"#,
                        c(x),
                        c(p.y(lo)),
                        c(x),
                        c(p.y(hi)),
                        c(x - 3.0),
                        c(p.y(lo)),
                        c(x + 3.0),
                        c(p.y(lo)),
                        c(x - 3.0),
                        c(p.y(hi)),
                        c(x + 3.0),
                        c(p.y(hi)),
                    ));
                }
                out.push_str(&format!(
                    r#"<g class="point" data-scale="{}" data-value="{:.6}" transform="translate({},{})">{}</g>"#,
                    q.m,
                    q.value,
                    c(x),
                    c(p.y(q.value)),
                    marker(k, colour, !dashed)
                ));
            }
            out.push_str("</g>");
        }
    }
}

fn interval_text(value: f64, interval: Option<(f64, f64)>) -> String {
    match interval {
        Some((lo, hi)) => format!("{} ({} to {})", num(value), num(lo), num(hi)),
        None => num(value),
    }
}

/// The table under the panels: the legend and the numbers.
fn table(out: &mut String, methods: &[MethodFigure], top: f64, together: bool) -> f64 {
    let cols = [44.0, 230.0, 390.0, 550.0, 710.0, 840.0, 905.0];
    let heads = ["Method", "I", "P", "R", "S", "Profile", "Grade"];
    for (x, h) in cols.iter().zip(heads) {
        out.push_str(&format!(
            r#"<text x="{}" y="{}" font-size="11" font-weight="600" fill="{INK}">{h}</text>"#,
            c(*x),
            c(top)
        ));
    }
    out.push_str(&format!(
        r#"<line x1="30" y1="{}" x2="{}" y2="{}" stroke="{GRID}" stroke-width="1"/>"#,
        c(top + 6.0),
        c(WIDTH - 30.0),
        c(top + 6.0)
    ));
    let mut y = top + 24.0;
    for (k, m) in methods.iter().enumerate() {
        let s = &m.summary;
        let colour = if together {
            COLOURS[k % COLOURS.len()]
        } else {
            COLOURS[0]
        };
        let shape = if together { k } else { 0 };
        out.push_str(&format!(
            r#"<g class="row" data-method="{k}"><title>{}</title>"#,
            esc(&m.name)
        ));
        if together {
            out.push_str(&format!(
                r#"<g transform="translate(31,{})">{}</g>"#,
                c(y - 4.0),
                marker(shape, colour, true)
            ));
        }
        let cell = |x: f64, body: &str| text(x, y, 11.0, INK, "start", body);
        out.push_str(&cell(cols[0], &esc(&short(&m.name))));
        for (x, a) in cols[1..4].iter().zip([&s.i, &s.p, &s.r]) {
            out.push_str(&cell(
                *x,
                &interval_text(a.value, a.interval.as_ref().map(|i| (i.lo, i.hi))),
            ));
        }
        out.push_str(&cell(
            cols[4],
            &interval_text(s.s, s.s_interval.as_ref().map(|i| (i.lo, i.hi))),
        ));
        out.push_str(&cell(cols[5], &s.profile));
        out.push_str(&cell(cols[6], &s.grade.to_string()));
        out.push_str("</g>");
        y += 20.0;
    }
    y
}

/// The line under the title: how many methods, and over how many splits their points are means.
/// A method with one split has no interval, so the line promises intervals only where they are
/// drawn.
fn subtitle(methods: &[MethodFigure]) -> String {
    let n = methods.len();
    let what = format!("{n} method{}", if n == 1 { "" } else { "s" });
    let lo = methods.iter().map(|m| m.summary.units).min().unwrap_or(0);
    let hi = methods.iter().map(|m| m.summary.units).max().unwrap_or(0);
    let level = methods
        .iter()
        .find_map(|m| m.summary.i.interval.as_ref().map(|i| i.level))
        .unwrap_or(0.95);
    let pct = (100.0 * level).round();
    if hi <= 1 {
        format!("{what} · one split, without intervals")
    } else if lo <= 1 {
        format!(
            "{what} · means over 1 to {hi} splits, with {pct}% intervals where there are two or more"
        )
    } else if lo == hi {
        format!("{what} · means over {hi} splits, with {pct}% intervals")
    } else {
        format!("{what} · means over {lo} to {hi} splits, with {pct}% intervals")
    }
}

/// The provenance lines, from the bottom of the figure.
fn provenance(methods: &[MethodFigure], t: &Thresholds) -> Vec<String> {
    let mut labels: Vec<&str> = methods
        .iter()
        .flat_map(|m| m.pi0_labels.iter().map(String::as_str))
        .collect();
    labels.sort_unstable();
    labels.dedup();
    let pi0 = match labels.as_slice() {
        [] => "not used".to_owned(),
        [one] => (*one).to_owned(),
        many => format!("{} labels (one per split or site)", many.len()),
    };
    let mut kappas: Vec<f64> = methods.iter().filter_map(|m| m.kappa).collect();
    kappas.sort_by(f64::total_cmp);
    kappas.dedup();
    let kappa = match kappas.as_slice() {
        [] => "n/a".to_owned(),
        [k] => format!("{k}"),
        many => many
            .iter()
            .map(|k| k.to_string())
            .collect::<Vec<_>>()
            .join(", "),
    };
    let fmt3 = |v: [f64; 3]| {
        v.iter()
            .map(|x| format!("{x:.2}"))
            .collect::<Vec<_>>()
            .join(" / ")
    };
    let placeholder = if *t == Thresholds::default() {
        " (placeholders)"
    } else {
        ""
    };
    let mut references: Vec<&str> = methods
        .iter()
        .flat_map(|m| m.reference_labels.iter().map(String::as_str))
        .collect();
    references.sort_unstable();
    references.dedup();
    let against = match references.as_slice() {
        [] => String::new(),
        [one] => format!(" · R against the reference {one} (not {METRIC_SET_2})"),
        many => format!(
            " · R against {} given references (not {METRIC_SET_2})",
            many.len()
        ),
    };
    vec![
        format!("{METRIC_SET_2} · applyverbalautopsy {PACKAGE_VERSION}"),
        format!("π₀: {pi0} · κ = {kappa}{against}"),
        format!(
            "Bands (I / P / R): none below {}; good from {}{placeholder}; none also where the interval reaches 0",
            fmt3(t.lower),
            fmt3(t.upper)
        ),
        format!("Data checksum {}", &figure_checksum(methods)[..16]),
    ]
}

/// SHA-256 over every method's name and per-split data checksums, in order.
pub fn figure_checksum(methods: &[MethodFigure]) -> String {
    let mut h = Sha256::new();
    for m in methods {
        h.update(m.name.as_bytes());
        h.update([0x1e]);
        for c in &m.checksums {
            h.update(c.as_bytes());
            h.update([0x1f]);
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The standard graphic of one or more methods, as SVG text.
pub fn graphic(methods: &[MethodFigure], options: &GraphicOptions) -> Result<String> {
    if methods.is_empty() {
        return Err(value_error("the graphic", "needs at least one method"));
    }
    let t = &methods[0].summary.thresholds;
    if methods.iter().any(|m| m.summary.thresholds != *t) {
        return Err(value_error(
            "the methods",
            "must be summarised with the same thresholds",
        ));
    }
    t.validate()?;
    let together = match options.layout {
        Layout::Auto => methods.len() <= MAX_OVERLAY,
        Layout::Together if methods.len() > MAX_OVERLAY => {
            return Err(value_error(
                format!("{} methods", methods.len()),
                format!(
                    "are too many to draw together (at most {MAX_OVERLAY}): use small multiples"
                ),
            ));
        }
        Layout::Together => true,
        Layout::SmallMultiples => false,
    };
    // One radial scale for every triangle.
    let mut drawn: Vec<f64> = t.lower.iter().chain(&t.upper).copied().collect();
    for m in methods {
        let s = &m.summary;
        for a in [&s.i, &s.p, &s.r] {
            drawn.push(a.value);
            if let Some(i) = &a.interval {
                drawn.push(i.hi);
            }
        }
    }
    let max = radial_max(&drawn);

    let mut body = String::new();
    let title = options
        .title
        .clone()
        .unwrap_or_else(|| "Gain on three axes".into());
    body.push_str(&format!(
        r#"<text x="30" y="32" font-size="16" font-weight="600" fill="{INK}">{}</text>"#,
        esc(&title)
    ));
    body.push_str(&text(30.0, 52.0, 12.0, INK2, "start", &subtitle(methods)));

    let table_top = if together {
        let centre = (250.0, 270.0);
        let radius = 160.0;
        triangle_frame(&mut body, centre, radius, max, t, (true, false, true));
        let n = methods.len();
        let mut below: Vec<(usize, String)> = Vec::new();
        for (k, m) in methods.iter().enumerate() {
            triangle_method(
                &mut body,
                centre,
                radius,
                max,
                (k, k, n),
                COLOURS[k],
                m,
                Some(&mut below),
            );
        }
        band_key(&mut body, 40.0, 410.0, &below);
        let refs: Vec<&MethodFigure> = methods.iter().collect();
        let scales = curve_scales(&refs);
        if !scales.is_empty() {
            let mut values = Vec::new();
            for m in methods {
                for q in m.any_mix.iter().chain(&m.realistic) {
                    values.push(q.value);
                    if let Some((lo, hi)) = q.interval {
                        values.push(lo);
                        values.push(hi);
                    }
                }
            }
            let (lo, hi, step) = y_range(&values);
            let panel = CurvePanel {
                left: 560.0,
                right: WIDTH - 30.0,
                top: 120.0,
                bottom: 380.0,
                lo,
                hi,
                scales,
            };
            curve_panel(&mut body, &refs, &panel, step);
            let caption = [
                "Left ends: SCA\u{2081} against each curve's centre (uniform; π₀).",
                "Right ends: P and R. Version 1's mean joint gain is the mean of the solid points.",
            ];
            for (i, line) in caption.iter().enumerate() {
                body.push_str(&text(
                    panel.left,
                    panel.bottom + 54.0 + 14.0 * i as f64,
                    10.0,
                    INK2,
                    "start",
                    line,
                ));
            }
        }
        500.0
    } else {
        let per_row = 4usize.min(methods.len());
        let cell_w = (WIDTH - 60.0) / per_row as f64;
        let radius = 78.0;
        let mut y0: f64 = 90.0;
        for (k, m) in methods.iter().enumerate() {
            let (row, col) = (k / per_row, k % per_row);
            let centre = (
                30.0 + cell_w * (col as f64 + 0.5),
                90.0 + 230.0 * row as f64 + radius + 10.0,
            );
            // The shared scale and the bands are labelled on the first triangle only.
            triangle_frame(&mut body, centre, radius, max, t, (k == 0, k == 0, false));
            triangle_method(
                &mut body,
                centre,
                radius,
                max,
                (k, 0, 1),
                COLOURS[0],
                m,
                None,
            );
            for (a, name) in AXIS_NAMES.iter().enumerate() {
                let (x, y) = triangle_point(centre, radius, a, max, max);
                let dy = if a == 0 { -6.0 } else { 14.0 };
                body.push_str(&text(x, y + dy, 10.0, INK2, "middle", name));
            }
            body.push_str(&text(
                centre.0,
                centre.1 + radius * 0.5 + 34.0,
                12.0,
                INK,
                "middle",
                &esc(&short(&m.name)),
            ));
            body.push_str(&text(
                centre.0,
                centre.1 + radius * 0.5 + 50.0,
                11.0,
                INK2,
                "middle",
                &format!(
                    "S {} · {} · grade {}",
                    num(m.summary.s),
                    m.summary.profile,
                    m.summary.grade
                ),
            ));
            if let Some(line) = below_zero(m) {
                body.push_str(&text(
                    centre.0,
                    centre.1 + radius * 0.5 + 64.0,
                    10.0,
                    INK2,
                    "middle",
                    &line,
                ));
            }
            y0 = y0.max(centre.1 + radius * 0.5 + 76.0);
        }
        y0 + 20.0
    };
    let end = table(&mut body, methods, table_top, together);
    let lines = provenance(methods, t);
    let mut y = end + 16.0;
    for line in &lines {
        body.push_str(&text(30.0, y, 10.0, INK2, "start", &esc(line)));
        y += 14.0;
    }
    let height = y + 10.0;
    let names: Vec<String> = methods.iter().map(|m| m.name.clone()).collect();
    let mut svg = String::new();
    svg.push_str(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" role="img" font-family="{FONT}">"#,
        w = c(WIDTH),
        h = c(height)
    ));
    svg.push_str(&format!(
        "<title>{}: {}</title>",
        esc(&title),
        esc(&names.join(", "))
    ));
    svg.push_str(&format!(
        "<desc>{} Full data checksum {}.</desc>",
        esc(&lines.join(". ")),
        figure_checksum(methods)
    ));
    svg.push_str(&format!(
        r#"<rect width="{}" height="{}" fill="{SURFACE}"/>"#,
        c(WIDTH),
        c(height)
    ));
    svg.push_str(&body);
    svg.push_str("</svg>\n");
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::super::axes::{Axes, summarise};
    use super::*;

    fn method(name: &str, splits: &[Axes]) -> MethodFigure {
        let summary = summarise(splits, 0.25, 0.95, &Thresholds::default()).unwrap();
        let curve = |base: f64| -> Vec<CurvePoint> {
            super::super::design::SCALES
                .iter()
                .enumerate()
                .map(|(k, &m)| CurvePoint {
                    m,
                    value: base + 0.05 * k as f64,
                    interval: Some((base + 0.05 * k as f64 - 0.03, base + 0.05 * k as f64 + 0.03)),
                })
                .collect()
        };
        MethodFigure {
            name: name.to_owned(),
            summary,
            any_mix: curve(0.2),
            realistic: curve(0.1),
            pi0_labels: vec!["GHE 2021, test".into(); splits.len()],
            reference_labels: Vec::new(),
            kappa: Some(30.0),
            checksums: (0..splits.len()).map(|k| format!("{k:064}")).collect(),
        }
    }

    fn three() -> Vec<MethodFigure> {
        vec![
            method(
                "A",
                &[
                    Axes {
                        i: 0.48,
                        p: 0.30,
                        r: 0.20,
                    },
                    Axes {
                        i: 0.50,
                        p: 0.32,
                        r: 0.24,
                    },
                    Axes {
                        i: 0.46,
                        p: 0.28,
                        r: 0.22,
                    },
                ],
            ),
            method(
                "B",
                &[
                    Axes {
                        i: 0.44,
                        p: 0.12,
                        r: 0.30,
                    },
                    Axes {
                        i: 0.42,
                        p: 0.16,
                        r: 0.28,
                    },
                    Axes {
                        i: 0.46,
                        p: 0.14,
                        r: 0.26,
                    },
                ],
            ),
            method(
                "C",
                &[
                    Axes {
                        i: 0.57,
                        p: 0.35,
                        r: -0.05,
                    },
                    Axes {
                        i: 0.55,
                        p: 0.33,
                        r: -0.02,
                    },
                    Axes {
                        i: 0.59,
                        p: 0.37,
                        r: 0.01,
                    },
                ],
            ),
        ]
    }

    /// The values of `attr` on every element carrying `class="{class}"`, with its translate.
    fn read_back(svg: &str, class: &str) -> Vec<(String, f64, f64, f64)> {
        let mut out = Vec::new();
        let tag = format!(r#"class="{class}""#);
        for (i, _) in svg.match_indices(&tag) {
            let rest = &svg[i..];
            let end = rest.find('>').unwrap();
            let el = &rest[..end];
            let attr = |name: &str| -> &str {
                let k = el.find(&format!(r#"{name}=""#)).unwrap() + name.len() + 2;
                &el[k..k + el[k..].find('"').unwrap()]
            };
            let key = if class == "vertex" {
                attr("data-axis").to_owned()
            } else {
                attr("data-scale").to_owned()
            };
            let value: f64 = attr("data-value").parse().unwrap();
            let tr = attr("transform");
            let xy = &tr["translate(".len()..tr.len() - 1];
            let (x, y) = xy.split_once(',').unwrap();
            out.push((key, value, x.parse().unwrap(), y.parse().unwrap()));
        }
        out
    }

    /// A minimal well-formedness check: tags balance, attributes are quoted, ampersands are
    /// entities.
    fn well_formed(svg: &str) -> std::result::Result<(), String> {
        let mut stack: Vec<String> = Vec::new();
        let mut rest = svg;
        while let Some(start) = rest.find('<') {
            let textual = &rest[..start];
            for (i, _) in textual.match_indices('&') {
                let tail = &textual[i..];
                let ok = ["&amp;", "&lt;", "&gt;", "&quot;", "&apos;"]
                    .iter()
                    .any(|e| tail.starts_with(e));
                if !ok {
                    return Err(format!(
                        "bare ampersand in {:?}",
                        &tail[..tail.len().min(20)]
                    ));
                }
            }
            let end = rest[start..].find('>').ok_or("unclosed tag")? + start;
            let tag = &rest[start + 1..end];
            if let Some(name) = tag.strip_prefix('/') {
                let open = stack.pop().ok_or("closing tag without opening")?;
                if open != name {
                    return Err(format!("</{name}> closes <{open}>"));
                }
            } else if !tag.ends_with('/') {
                let name = tag.split_whitespace().next().unwrap_or("").to_owned();
                stack.push(name);
            }
            if tag.matches('"').count() % 2 != 0 {
                return Err(format!("unbalanced quotes in <{tag}>"));
            }
            rest = &rest[end + 1..];
        }
        if stack.is_empty() {
            Ok(())
        } else {
            Err(format!("unclosed: {stack:?}"))
        }
    }

    /// Every vertex sits where its value puts it, and every curve point too.
    #[test]
    fn marks_sit_where_their_numbers_put_them() {
        let methods = three();
        let svg = graphic(&methods, &GraphicOptions::default()).unwrap();
        well_formed(&svg).unwrap();
        let vertices = read_back(&svg, "vertex");
        assert_eq!(vertices.len(), 9);
        for (k, chunk) in vertices.chunks(3).enumerate() {
            let s = &methods[k].summary;
            for (a, (axis, value, x, y)) in chunk.iter().enumerate() {
                assert_eq!(axis, AXIS_NAMES[a]);
                let want = [s.i.value, s.p.value, s.r.value][a];
                assert!((value - want).abs() < 1e-6);
                // C's I (0.57) sets the radial scale to 0.75.
                let (ex, ey) = triangle_point((250.0, 270.0), 160.0, a, want, 0.75);
                assert!(
                    (x - ex).abs() < 0.01 && (y - ey).abs() < 0.01,
                    "{axis}: {x},{y}"
                );
            }
        }
        // C's R is below 0: drawn at the centre, hollow, its value printed.
        let (_, r, x, y) = &vertices[8];
        assert!(*r < 0.0 && (*x - 250.0).abs() < 0.01 && (*y - 270.0).abs() < 0.01);
        assert!(svg.contains("R \u{2212}0.020") && svg.contains("Below 0, drawn at the centre"));
        let points = read_back(&svg, "point");
        assert_eq!(points.len(), 30);
        for (scale, value, _, y) in &points {
            assert!(scale == "inf" || scale.parse::<u64>().is_ok());
            assert!((0.0..1.0).contains(value) && (120.0..=380.0).contains(y));
        }
    }

    #[test]
    fn radial_scale() {
        assert_eq!(radial_max(&[0.1, 0.24]), 0.25);
        assert_eq!(radial_max(&[0.1, 0.26]), 0.5);
        assert_eq!(radial_max(&[0.9, f64::NAN]), 1.0);
        assert_eq!(radial_max(&[1.3]), 1.0);
        // A value above the scale sits at the rim; one below 0 at the centre.
        assert_eq!(
            triangle_point((0.0, 0.0), 100.0, 0, 2.0, 1.0),
            (0.0, -100.0)
        );
        assert_eq!(triangle_point((0.0, 0.0), 100.0, 1, -0.3, 1.0), (0.0, 0.0));
    }

    /// The same input gives the same bytes, and the SVG is well formed (tests 4 and 5).
    #[test]
    fn deterministic_and_well_formed() {
        let a = graphic(&three(), &GraphicOptions::default()).unwrap();
        let b = graphic(&three(), &GraphicOptions::default()).unwrap();
        assert_eq!(a, b);
        well_formed(&a).unwrap();
        assert!(well_formed("<a><b></a>").is_err());
        assert!(well_formed("<a>x & y</a>").is_err());
    }

    /// The edge cases.
    #[test]
    fn edge_cases() {
        // One method, all axes in one band, a single split (no intervals).
        let one = vec![method(
            "only",
            &[Axes {
                i: 0.02,
                p: 0.01,
                r: 0.03,
            }],
        )];
        let svg = graphic(&one, &GraphicOptions::default()).unwrap();
        well_formed(&svg).unwrap();
        assert!(svg.contains("N-N-N") && !svg.contains("class=\"whisker\""));
        // The subtitle promises no interval that is not drawn.
        assert!(svg.contains("1 method · one split, without intervals"));
        assert!(!svg.contains("% intervals"));
        // An interval crossing 0.
        let crossing = vec![method(
            "crossing",
            &[
                Axes {
                    i: 0.3,
                    p: 0.2,
                    r: -0.1,
                },
                Axes {
                    i: 0.3,
                    p: 0.2,
                    r: 0.15,
                },
            ],
        )];
        let svg = graphic(&crossing, &GraphicOptions::default()).unwrap();
        well_formed(&svg).unwrap();
        assert!(svg.contains("1 method · means over 2 splits, with 95% intervals"));
        // Methods with different numbers of splits: intervals only where there are two or more.
        let mixed = vec![one[0].clone(), crossing[0].clone()];
        let svg = graphic(&mixed, &GraphicOptions::default()).unwrap();
        well_formed(&svg).unwrap();
        assert!(svg.contains(
            "2 methods · means over 1 to 2 splits, with 95% intervals where there are two or more"
        ));
        // Long names and names that are not ASCII; markup in a name is escaped.
        let mut odd = three();
        odd[0].name = "InSilicoVA <calibrated> & tuned for Ségou, Côte d'Ivoire".into();
        odd[1].name = "死因推定".into();
        let svg = graphic(&odd, &GraphicOptions::default()).unwrap();
        well_formed(&svg).unwrap();
        assert!(svg.contains("&lt;calibrated&gt; &amp; tuned"));
        assert!(svg.contains("死因推定"));
        assert!(svg.contains("…"));
        // Without the realistic curve: no dashed curve for that method.
        let mut no_r = three();
        no_r[1].realistic.clear();
        let svg = graphic(&no_r, &GraphicOptions::default()).unwrap();
        assert_eq!(read_back(&svg, "point").len(), 25);
        // More methods than colours: small multiples, one colour, every method drawn.
        let mut many = three();
        many.extend(three());
        for (k, m) in many.iter_mut().enumerate() {
            m.name = format!("method {k}");
        }
        let svg = graphic(&many, &GraphicOptions::default()).unwrap();
        well_formed(&svg).unwrap();
        assert_eq!(read_back(&svg, "vertex").len(), 18);
        assert!(!svg.contains(COLOURS[1]));
        assert!(
            graphic(
                &many,
                &GraphicOptions {
                    layout: Layout::Together,
                    title: None
                }
            )
            .is_err()
        );
        assert!(graphic(&[], &GraphicOptions::default()).is_err());
    }

    #[test]
    fn provenance_is_carried() {
        let svg = graphic(&three(), &GraphicOptions::default()).unwrap();
        assert!(svg.contains("ava-metrics/2"));
        assert!(svg.contains("GHE 2021, test"));
        assert!(svg.contains("κ = 30") && !svg.contains("provisional"));
        assert!(svg.contains("(placeholders)"));
        assert!(svg.contains(&figure_checksum(&three())));
        assert!(!svg.contains("R against"));
        let mut given = three();
        given[0].reference_labels = vec!["uniform".into(); 3];
        let svg = graphic(&given, &GraphicOptions::default()).unwrap();
        assert!(svg.contains("R against the reference uniform (not ava-metrics/2)"));
    }

    #[test]
    fn curves_over_splits() {
        use super::super::joint::Scale;
        let curve = |v: f64| Curve {
            rule: super::super::joint::Rule::Counted,
            scales: vec![Scale {
                m: Size::Whole,
                gain: v,
                se: 0.0,
                draws: 0,
                short_of_target: false,
                error: 0.0,
                reference: 1.0,
                exact: true,
                size: None,
                errors: Vec::new(),
            }],
        };
        let (a, b, c3) = (curve(0.1), curve(0.2), curve(0.3));
        let s = summarise_curves(&[&a, &b, &c3], 0.25, 0.95).unwrap();
        assert!((s[0].value - 0.2).abs() < 1e-15);
        let ci = corrected_interval(&[0.1, 0.2, 0.3], 0.25, 0.95).unwrap();
        assert_eq!(s[0].interval, Some((ci.lo, ci.hi)));
        assert!(summarise_curves(&[], 0.25, 0.95).unwrap().is_empty());
    }
}
