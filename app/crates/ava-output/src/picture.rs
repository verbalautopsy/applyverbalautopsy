//! The plot of the causes' shares, as plain shapes. The app draws them on the screen, and
//! [`Picture::pdf`] writes them to a file, so both show the same.

use std::fmt::Write as _;

use crate::causes::{Csmf, Method, Spread};
use crate::compare::Compared;
use crate::written;

/// A colour by its use, for a light or a dark background.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    Text,
    Soft,
    Line,
    Data([u8; 3]),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Middle,
    Right,
}

/// A shape, with its place from the top left corner.
#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    Bar {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        ink: Ink,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        width: f32,
        ink: Ink,
    },
    Dot {
        at: (f32, f32),
        radius: f32,
        ink: Ink,
    },
    /// `y` is the middle of the letters.
    Text {
        x: f32,
        y: f32,
        side: Side,
        size: f32,
        strong: bool,
        ink: Ink,
        text: String,
    },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub width: f32,
    pub height: f32,
    pub shapes: Vec<Shape>,
    /// The top and bottom of each cause's row, in the order of the shares.
    pub rows: Vec<(f32, f32)>,
}

/// The colours a user can choose, after pyOpenVA: five of one hue, and three that run along the
/// size of the share.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Colours {
    Blue,
    Grey,
    Green,
    Orange,
    Red,
    Viridis,
    Plasma,
    Inferno,
}

impl Colours {
    pub const ALL: [Colours; 8] = [
        Colours::Blue,
        Colours::Grey,
        Colours::Green,
        Colours::Orange,
        Colours::Red,
        Colours::Viridis,
        Colours::Plasma,
        Colours::Inferno,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Colours::Blue => "Blue",
            Colours::Grey => "Grey",
            Colours::Green => "Green",
            Colours::Orange => "Orange",
            Colours::Red => "Red",
            Colours::Viridis => "Viridis",
            Colours::Plasma => "Plasma",
            Colours::Inferno => "Inferno",
        }
    }

    /// The colour of a share that is `part` of the largest. A colour of one hue stands out from white
    /// and from black by 3 to 1 or more. The two ends of a map do not, one on white and one on black:
    /// the plots write every share in words too.
    pub fn at(self, part: f64) -> [u8; 3] {
        let stops: &[[u8; 3]] = match self {
            Colours::Blue => &[[0x3D, 0x8B, 0xFF]],
            Colours::Grey => &[[0x7A, 0x82, 0x8E]],
            Colours::Green => &[[0x2C, 0x9C, 0x5A]],
            Colours::Orange => &[[0xE0, 0x7B, 0x16]],
            Colours::Red => &[[0xD6, 0x45, 0x45]],
            // Matplotlib's maps at 0.15, 0.35, 0.55 and 0.75, without their palest and darkest ends.
            Colours::Viridis => &[
                [0x46, 0x33, 0x7F],
                [0x31, 0x68, 0x8E],
                [0x1F, 0x9A, 0x8A],
                [0x5E, 0xC9, 0x62],
            ],
            Colours::Plasma => &[
                [0x5C, 0x01, 0xA6],
                [0xA3, 0x1D, 0x99],
                [0xDA, 0x5A, 0x6A],
                [0xF8, 0x95, 0x40],
            ],
            Colours::Inferno => &[
                [0x57, 0x10, 0x6E],
                [0x8A, 0x22, 0x6A],
                [0xD2, 0x42, 0x4D],
                [0xF3, 0x78, 0x19],
            ],
        };
        let at = part.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
        let low = (at.floor() as usize).min(stops.len() - 1);
        let high = (low + 1).min(stops.len() - 1);
        let mix = |k: usize| {
            let (a, b) = (f64::from(stops[low][k]), f64::from(stops[high][k]));
            (a + (b - a) * (at - low as f64)).round() as u8
        };
        [mix(0), mix(1), mix(2)]
    }
}

/// What the user chose to see.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct View {
    /// How many causes.
    pub top: usize,
    pub percent: bool,
    pub colours: Colours,
}

/// How wide a text is at a size.
pub type Measure<'a> = &'a dyn Fn(&str, f32) -> f32;

const SIZE: f32 = 13.0;
const ROW: f32 = 26.0;

/// No scale ends before this share: a group whose deaths are all undetermined has only zeros.
const LEAST: f64 = 0.005;

/// The most a scale should show for shares up to `top`, and the step between its marks.
fn scale(top: f64) -> (f64, f64) {
    let rough = top.max(1e-6) / 5.0;
    let power = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .map(|m| m * power)
        .into_iter()
        .find(|s| *s >= rough * 0.999_999)
        .unwrap_or(rough);
    ((top / step - 1e-9).ceil().max(1.0) * step, step)
}

/// What the plots of several groups have in common, so that they can be compared: a bar of the same
/// length is the same share in all of them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Reach {
    /// How far the scale must go.
    most: f64,
    /// How wide the longest of the causes' names is.
    names: f32,
}

impl Reach {
    fn of<'a>(shown: impl Iterator<Item = (&'a str, f64)>, measure: Measure) -> Self {
        let none = Self {
            most: 0.0,
            names: 0.0,
        };
        shown.fold(none, |r, (label, end)| Self {
            most: r.most.max(end),
            names: r.names.max(measure(label, SIZE)),
        })
    }
}

/// What the plots of these groups need for the causes shown.
pub fn reach<'a>(
    groups: impl IntoIterator<Item = &'a Csmf>,
    view: View,
    measure: Measure,
) -> Reach {
    let all = groups
        .into_iter()
        .flat_map(|g| g.shares.iter().take(view.top));
    let end = |s: &crate::causes::Share| s.spread.map_or(s.share, |x| x.upper.max(s.share));
    Reach::of(all.map(|s| (s.label.as_str(), end(s))), measure)
}

/// The same for the plots of both methods.
pub fn reach_of_both<'a>(
    groups: impl IntoIterator<Item = &'a Compared>,
    view: View,
    measure: Measure,
) -> Reach {
    let all = groups
        .into_iter()
        .flat_map(|g| g.shares.iter().take(view.top));
    let end = |p: &crate::compare::Pair| {
        let upper = p.spread.map_or(0.0, |s| s.upper);
        p.interva.max(p.insilico).max(upper)
    };
    Reach::of(all.map(|p| (p.label.as_str(), end(p))), measure)
}

/// Where the names and the scale go.
struct Plane {
    /// Where the scale begins, right of the names.
    names: f32,
    room: f32,
    top: f64,
}

impl Plane {
    /// Draws the scale for rows from `from` to `to`, as far as it must reach or just past it.
    fn new(
        reach: Reach,
        (width, from, to): (f32, f32, f32),
        percent: bool,
        shapes: &mut Vec<Shape>,
    ) -> Self {
        let names = reach.names.min(width * 0.5) + 12.0;
        let (top, step) = scale(reach.most.clamp(LEAST, 1.0));
        let plane = Plane {
            names,
            room: (width - names - 70.0).max(40.0),
            top,
        };
        for k in 0..=(top / step).round() as usize {
            let at = k as f64 * step;
            shapes.push(Shape::Line {
                from: (plane.x(at), from),
                to: (plane.x(at), to),
                width: if k == 0 { 1.0 } else { 0.5 },
                ink: Ink::Line,
            });
            shapes.push(text(
                (plane.x(at), to + 11.0),
                Side::Middle,
                SIZE - 2.0,
                Ink::Soft,
                mark(at, step, percent),
            ));
        }
        plane
    }

    fn x(&self, share: f64) -> f32 {
        self.names + (share / self.top) as f32 * self.room
    }

    fn name(&self, label: &str, y: f32, measure: Measure) -> Shape {
        let label = fit(label, self.names - 12.0, measure);
        text((self.names - 10.0, y), Side::Right, SIZE, Ink::Text, label)
    }

    fn bar(&self, share: f64, y: f32, height: f32, ink: Ink) -> Shape {
        Shape::Bar {
            x: self.names,
            y: y - height / 2.0,
            width: (self.x(share) - self.names).max(0.5),
            height,
            ink,
        }
    }

    /// A dot with its interval, if it has one. Gives how far right it goes.
    fn dot(
        &self,
        share: f64,
        spread: Option<Spread>,
        y: f32,
        ink: Ink,
        shapes: &mut Vec<Shape>,
    ) -> f32 {
        let mut right = self.x(share);
        if let Some(i) = spread {
            right = right.max(self.x(i.upper));
            let mut line = |from, to| {
                shapes.push(Shape::Line {
                    from,
                    to,
                    width: 2.0,
                    ink,
                });
            };
            line((self.x(i.lower), y), (self.x(i.upper), y));
            for e in [i.lower, i.upper] {
                line((self.x(e), y - 4.0), (self.x(e), y + 4.0));
            }
        }
        shapes.push(Shape::Dot {
            at: (self.x(share), y),
            radius: 5.0,
            ink,
        });
        right
    }
}

fn text((x, y): (f32, f32), side: Side, size: f32, ink: Ink, text: String) -> Shape {
    Shape::Text {
        x,
        y,
        side,
        size,
        strong: false,
        ink,
        text,
    }
}

/// The shares as bars, or as dots with their intervals where there are any. `reach` is that of all
/// the plots shown together.
pub fn plot(csmf: &Csmf, view: View, width: f32, reach: Reach, measure: Measure) -> Picture {
    let shown = &csmf.shares[..view.top.min(csmf.shares.len())];
    let bottom = shown.len() as f32 * ROW + 4.0;
    let mut shapes = Vec::new();
    let plane = Plane::new(reach, (width, 0.0, bottom), view.percent, &mut shapes);
    let largest = shown.first().map_or(1.0, |s| s.share).max(1e-12);
    let intervals = csmf.shares.iter().any(|s| s.spread.is_some());
    let mut rows = Vec::new();
    for (k, s) in shown.iter().enumerate() {
        let middle = (k as f32 + 0.5) * ROW + 2.0;
        rows.push((middle - ROW / 2.0, middle + ROW / 2.0));
        let ink = Ink::Data(view.colours.at(s.share / largest));
        shapes.push(plane.name(&s.label, middle, measure));
        let right = if intervals {
            plane.dot(s.share, s.spread, middle, ink, &mut shapes)
        } else {
            shapes.push(plane.bar(s.share, middle, 16.0, ink));
            plane.x(s.share)
        };
        let share = written(s.share, view.percent);
        shapes.push(text(
            (right + 8.0, middle),
            Side::Left,
            SIZE,
            Ink::Text,
            share,
        ));
    }
    Picture {
        width,
        height: bottom + 22.0,
        shapes,
        rows,
    }
}

/// The colours of InterVA5 and InSilicoVA side by side: far apart also for colour-blind readers.
/// The shapes differ too.
pub const OF_METHODS: [Colours; 2] = [Colours::Blue, Colours::Orange];

/// Both methods' shares of each cause: InterVA5's as a bar, and InSilicoVA's below it as a dot with
/// its interval.
pub fn plot_both(
    both: &Compared,
    view: View,
    width: f32,
    reach: Reach,
    measure: Measure,
) -> Picture {
    const TALL: f32 = 40.0;
    const LANE: f32 = 9.0;
    const KEY: f32 = 26.0;
    let shown = &both.shares[..view.top.min(both.shares.len())];
    let bottom = KEY + shown.len() as f32 * TALL + 4.0;
    let mut shapes = Vec::new();
    let plane = Plane::new(reach, (width, KEY, bottom), view.percent, &mut shapes);
    let [one, two] = OF_METHODS.map(|c| Ink::Data(c.at(1.0)));

    // The key.
    let [first, second] = [Method::InterVa5, Method::InSilicoVa].map(Method::name);
    let second = format!("{second}, with its 95% interval");
    let mut x = plane
        .names
        .min(width - measure(first, SIZE) - measure(&second, SIZE) - 90.0);
    x = x.max(0.0);
    shapes.push(Shape::Bar {
        x,
        y: 5.0,
        width: 18.0,
        height: 10.0,
        ink: one,
    });
    x += 24.0;
    shapes.push(text((x, 10.0), Side::Left, SIZE, Ink::Text, first.into()));
    x += measure(first, SIZE) + 20.0;
    shapes.push(Shape::Line {
        from: (x, 10.0),
        to: (x + 22.0, 10.0),
        width: 2.0,
        ink: two,
    });
    shapes.push(Shape::Dot {
        at: (x + 11.0, 10.0),
        radius: 5.0,
        ink: two,
    });
    shapes.push(text((x + 28.0, 10.0), Side::Left, SIZE, Ink::Text, second));

    let mut rows = Vec::new();
    for (k, p) in shown.iter().enumerate() {
        let middle = KEY + (k as f32 + 0.5) * TALL + 2.0;
        rows.push((middle - TALL / 2.0, middle + TALL / 2.0));
        shapes.push(plane.name(&p.label, middle, measure));
        let (above, below) = (middle - LANE, middle + LANE);
        shapes.push(plane.bar(p.interva, above, 10.0, one));
        let right = plane.dot(p.insilico, p.spread, below, two, &mut shapes);
        for (right, y, share) in [
            (plane.x(p.interva), above, p.interva),
            (right, below, p.insilico),
        ] {
            let share = written(share, view.percent);
            shapes.push(text(
                (right + 8.0, y),
                Side::Left,
                SIZE - 1.0,
                Ink::Text,
                share,
            ));
        }
    }
    Picture {
        width,
        height: bottom + 22.0,
        shapes,
        rows,
    }
}

/// A number on the scale, with no more digits than its step needs.
fn mark(at: f64, step: f64, percent: bool) -> String {
    let (at, step) = if percent {
        (100.0 * at, 100.0 * step)
    } else {
        (at, step)
    };
    let digits = (-step.log10() - 1e-9).ceil().max(0.0) as usize;
    let sign = if percent { "%" } else { "" };
    format!("{at:.digits$}{sign}")
}

/// The text, cut to the room there is.
fn fit(text: &str, room: f32, measure: Measure) -> String {
    if measure(text, SIZE) <= room {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    while out.pop().is_some() && measure(&out, SIZE) + measure("...", SIZE) > room {}
    out.trim_end().to_owned() + "..."
}

/// The widths of Helvetica's letters from the space to the tilde, in thousandths of its size.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// How wide a text is in the PDF.
pub fn helvetica(text: &str, size: f32) -> f32 {
    let one = |c: char| {
        let at = (c as usize).checked_sub(32);
        at.and_then(|k| WIDTHS.get(k)).map_or(556, |w| *w)
    };
    text.chars().map(|c| f32::from(one(c))).sum::<f32>() * size / 1000.0
}

const MARGIN: f32 = 36.0;

impl Shape {
    fn lower(mut self, by: f32) -> Self {
        match &mut self {
            Shape::Bar { y, .. } | Shape::Text { y, .. } => *y += by,
            Shape::Line { from, to, .. } => {
                from.1 += by;
                to.1 += by;
            }
            Shape::Dot { at, .. } => at.1 += by,
        }
        self
    }
}

impl Picture {
    /// Pictures under each other, each below its own title.
    pub fn stacked(parts: Vec<(String, Picture)>) -> Picture {
        let mut all = Picture {
            width: 0.0,
            height: 0.0,
            shapes: Vec::new(),
            rows: Vec::new(),
        };
        for (title, part) in parts {
            if all.height > 0.0 {
                all.height += 18.0;
            }
            all.shapes.push(Shape::Text {
                x: 0.0,
                y: all.height + 8.0,
                side: Side::Left,
                size: SIZE,
                strong: true,
                ink: Ink::Text,
                text: title,
            });
            let by = all.height + 24.0;
            all.width = all.width.max(part.width);
            all.height = by + part.height;
            all.shapes
                .extend(part.shapes.into_iter().map(|s| s.lower(by)));
            all.rows
                .extend(part.rows.iter().map(|(a, b)| (a + by, b + by)));
        }
        all
    }

    /// The picture on one page of its own size, with a title and lines of explanation above.
    /// The letters are Helvetica, which every PDF reader has.
    pub fn pdf(&self, title: &str, about: &[String]) -> Vec<u8> {
        let about: Vec<String> = about
            .iter()
            .flat_map(|l| folded(l, 10.0, self.width))
            .collect();
        let head = 26.0 + 15.0 * about.len() as f32 + 12.0;
        let (width, height) = (self.width + 2.0 * MARGIN, self.height + head + 2.0 * MARGIN);
        let mut out = String::new();
        let mut put = |shape: &Shape, down: f32| draw(&mut out, shape, height - down);
        let text = |y, size, strong, ink, text: &str| Shape::Text {
            x: 0.0,
            y,
            side: Side::Left,
            size,
            strong,
            ink,
            text: text.to_owned(),
        };
        put(&text(8.0, 16.0, true, Ink::Text, title), MARGIN);
        for (k, line) in (0u8..).zip(&about) {
            let y = 30.0 + 15.0 * f32::from(k);
            put(&text(y, 10.0, false, Ink::Soft, line), MARGIN);
        }
        for s in &self.shapes {
            put(s, MARGIN + head);
        }
        file(width, height, &out)
    }
}

/// Whether a picture's file can show every letter of a text.
pub fn writable(text: &str) -> bool {
    text.contains('?') || !escaped(text).contains('?')
}

/// A text in lines no wider than `width`: at spaces, and inside a word that is longer than a line.
fn folded(text: &str, size: f32, width: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_inclusive(' ') {
        let line = &lines[lines.len() - 1];
        if !line.is_empty() && helvetica(&format!("{line}{word}"), size) > width {
            lines.push(String::new());
        }
        for c in word.chars() {
            let line = &lines[lines.len() - 1];
            if helvetica(&format!("{line}{c}"), size) > width {
                lines.push(String::new());
            }
            if let Some(line) = lines.last_mut() {
                line.push(c);
            }
        }
    }
    lines
}

/// Draws a shape, with `top` the height of its zero above the page's foot.
fn draw(out: &mut String, shape: &Shape, top: f32) {
    let colour = |ink: Ink| {
        let [r, g, b] = match ink {
            Ink::Text => [0x22; 3],
            Ink::Soft => [0x5C; 3],
            Ink::Line => [0xC4; 3],
            Ink::Data(c) => c,
        }
        .map(|v| f32::from(v) / 255.0);
        format!("{r:.3} {g:.3} {b:.3}")
    };
    // Writing to a string cannot fail.
    let _ = match shape {
        Shape::Bar {
            x,
            y,
            width,
            height,
            ink,
        } => writeln!(
            out,
            "{} rg {:.2} {:.2} {width:.2} {height:.2} re f",
            colour(*ink),
            x + MARGIN,
            top - y - height
        ),
        Shape::Line {
            from,
            to,
            width,
            ink,
        } => writeln!(
            out,
            "{} RG {width:.2} w {:.2} {:.2} m {:.2} {:.2} l S",
            colour(*ink),
            from.0 + MARGIN,
            top - from.1,
            to.0 + MARGIN,
            top - to.1
        ),
        // A line of no length with round ends is a disc.
        Shape::Dot { at, radius, ink } => writeln!(
            out,
            "q 1 J {} RG {:.2} w {x:.2} {y:.2} m {x:.2} {y:.2} l S Q",
            colour(*ink),
            2.0 * radius,
            x = at.0 + MARGIN,
            y = top - at.1
        ),
        Shape::Text {
            x,
            y,
            side,
            size,
            strong,
            ink,
            text,
        } => {
            let back = match side {
                Side::Left => 0.0,
                Side::Middle => helvetica(text, *size) / 2.0,
                Side::Right => helvetica(text, *size),
            };
            writeln!(
                out,
                "BT {} rg /F{} {size:.2} Tf {:.2} {:.2} Td ({}) Tj ET",
                colour(*ink),
                if *strong { 2 } else { 1 },
                x + MARGIN - back,
                top - y - size * 0.35,
                escaped(text)
            )
        }
    };
}

/// A text for the file's own encoding (Windows Western European). Other letters become "?".
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let code = match c {
            '–' => 0x96,
            '’' => 0x92,
            '…' => 0x85,
            ' '..='~' | '\u{a1}'..='\u{ff}' => c as u32,
            _ => u32::from('?'),
        };
        match char::from_u32(code) {
            Some(c @ ('(' | ')' | '\\')) => out.extend(['\\', c]),
            Some(c) if c.is_ascii() => out.push(c),
            _ => {
                let _ = write!(out, "\\{code:03o}");
            }
        }
    }
    out
}

/// A PDF file of one page.
fn file(width: f32, height: f32, content: &str) -> Vec<u8> {
    let font = |name: &str| {
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>")
    };
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>"
        ),
        format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ),
        font("Helvetica"),
        font("Helvetica-Bold"),
        format!("<< /Producer (AVA {}) >>", env!("CARGO_PKG_VERSION")),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut places = Vec::new();
    for (k, object) in objects.iter().enumerate() {
        places.push(out.len());
        let _ = writeln!(out, "{} 0 obj\n{object}\nendobj", k + 1);
    }
    let start = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", places.len() + 1);
    for p in &places {
        let _ = writeln!(out, "{p:010} 00000 n ");
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{start}\n%%EOF\n",
        places.len() + 1
    );
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_ends_just_past_the_largest_share() {
        for (top, want) in [
            (0.13, (0.15, 0.05)),
            (0.1, (0.1, 0.02)),
            (0.42, (0.5, 0.1)),
            (0.9, (1.0, 0.2)),
        ] {
            let (most, step) = scale(top);
            assert!(
                (most - want.0).abs() < 1e-9 && (step - want.1).abs() < 1e-9,
                "{top}: {most} {step}"
            );
        }
        assert_eq!(mark(0.15, 0.05, true), "15%");
        assert_eq!(mark(0.15, 0.05, false), "0.15");
        assert_eq!(mark(0.005, 0.005, true), "0.5%");
    }

    #[test]
    fn a_text_is_written_safely() {
        assert_eq!(escaped("a(b)\\ é – 死"), "a\\(b\\)\\\\ \\351 \\226 ?");
    }

    #[test]
    fn a_long_line_is_folded() {
        let name = format!("Data: {} {}.csv", "deaths of 2025", "x".repeat(200));
        let lines = folded(&name, 10.0, 300.0);
        assert!(lines.len() > 3 && lines.concat() == name);
        assert!(lines.iter().all(|l| helvetica(l, 10.0) <= 300.0));
        assert!(writable("a? é") && !writable("死"));
    }

    #[test]
    fn one_hue_stays_and_a_map_runs() {
        assert_eq!(Colours::Blue.at(0.1), Colours::Blue.at(1.0));
        assert_eq!(Colours::Viridis.at(0.0), [0x46, 0x33, 0x7F]);
        assert_eq!(Colours::Viridis.at(1.0), [0x5E, 0xC9, 0x62]);
    }
}
