//! AVA's look: its typeface, colours and spacing, light and dark.

use std::sync::Arc;

use eframe::egui::{
    Color32, Context, FontData, FontDefinitions, FontFamily, Stroke, TextStyle, Theme, vec2,
};

/// The blues of AVA's logo (the folder `brand` of the public repository).
pub const DARK_BLUE: Color32 = Color32::from_rgb(0x0B, 0x2E, 0x83);
pub const BLUE: Color32 = Color32::from_rgb(0x3D, 0x8B, 0xFF);
const PALE_BLUE: Color32 = Color32::from_rgb(0xCF, 0xE6, 0xFF);

/// The ground of a panel that talks to the user.
pub fn note(dark: bool) -> Color32 {
    match dark {
        true => Color32::from_rgb(0x16, 0x23, 0x3C),
        false => Color32::from_rgb(0xE6, 0xF1, 0xFF),
    }
}

const STRONG: &str = "strong";

pub fn strong() -> FontFamily {
    FontFamily::Name(STRONG.into())
}

pub fn apply(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        (
            "Inter",
            &include_bytes!("../assets/fonts/Inter-Regular.ttf")[..],
        ),
        (
            "Inter SemiBold",
            &include_bytes!("../assets/fonts/Inter-SemiBold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    let spare = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, first) in [
        (FontFamily::Proportional, "Inter"),
        (strong(), "Inter SemiBold"),
    ] {
        let mut names = vec![first.to_owned()];
        names.extend(spare.iter().cloned());
        fonts.families.insert(family, names);
    }
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        for (style, size) in [
            (TextStyle::Body, 14.0),
            (TextStyle::Button, 14.0),
            (TextStyle::Small, 12.0),
            (TextStyle::Heading, 22.0),
        ] {
            if let Some(font) = s.text_styles.get_mut(&style) {
                font.size = size;
                if style == TextStyle::Heading {
                    font.family = strong();
                }
            }
        }
    });
    for theme in [Theme::Light, Theme::Dark] {
        let light = theme == Theme::Light;
        ctx.style_mut_of(theme, |s| {
            let v = &mut s.visuals;
            let ink = Color32::from_gray(if light { 0x22 } else { 0xE4 });
            v.override_text_color = None;
            v.widgets.noninteractive.fg_stroke.color = ink;
            v.widgets.inactive.fg_stroke.color = ink;
            v.weak_text_color = Some(Color32::from_gray(if light { 0x5C } else { 0xA4 }));
            (v.selection.bg_fill, v.selection.stroke) = if light {
                (PALE_BLUE, Stroke::new(1.0, DARK_BLUE))
            } else {
                (
                    Color32::from_rgb(0x1D, 0x46, 0x8F),
                    Stroke::new(1.0, Color32::WHITE),
                )
            };
            // Fields and buttons have an edge, so they are easy to find on a poor screen.
            v.widgets.inactive.bg_stroke =
                Stroke::new(1.0, Color32::from_gray(if light { 0xB4 } else { 0x58 }));
        });
    }
}

/// Page Up and Page Down move what scrolls, for those who use no mouse. Call last in the area.
pub fn page_keys(ui: &eframe::egui::Ui) {
    use eframe::egui::Key;
    let pages = ui.input(|i| {
        let pressed = |key| i.num_presses(key) as f32;
        pressed(Key::PageUp) - pressed(Key::PageDown)
    });
    if pages != 0.0 {
        let page = (ui.clip_rect().height() - 40.0).max(40.0);
        ui.scroll_with_delta(vec2(0.0, pages * page));
    }
}

/// The room for the buttons below a page. In a narrow window they take a second line.
fn foot(ui: &eframe::egui::Ui, usual: f32) -> f32 {
    usual
        + if ui.available_width() < 620.0 {
            40.0
        } else {
            0.0
        }
}

/// The height for what scrolls above a page's buttons. There is always some, however low the
/// window is.
pub fn room(ui: &eframe::egui::Ui, usual: f32) -> f32 {
    (ui.available_height() - foot(ui, usual)).max(60.0)
}

/// Whether the window is so low that a page scrolls whole, but for its buttons.
pub fn low(ui: &eframe::egui::Ui) -> bool {
    ui.available_height() < 460.0
}
