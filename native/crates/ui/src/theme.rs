//! The look as egui values: the colours under the web build's `styles.css` `:root` names, in the
//! Crypt look's palette (crate::crypt::colour: brass for the gold and the accent, bone for the
//! ink), and the visuals that put them on egui's own widgets.

use egui::Color32;

/// `--panel`: the translucent dark of every panel.
pub const PANEL: Color32 = Color32::from_rgba_premultiplied(6, 8, 11, 199);
/// `--panel-border`.
pub const PANEL_BORDER: Color32 = Color32::from_rgba_premultiplied(31, 31, 31, 31);
/// `--accent`.
pub const ACCENT: Color32 = Color32::from_rgb(0xd1, 0xbd, 0x8f);
/// `--danger`.
pub const DANGER: Color32 = Color32::from_rgb(0xd9, 0x6a, 0x58);
/// `--gold`, `--gold-bright`.
pub const GOLD: Color32 = Color32::from_rgb(0xd1, 0xbd, 0x8f);
pub const GOLD_BRIGHT: Color32 = Color32::from_rgb(0xe8, 0xdc, 0xc0);
/// `--ink`, `--ink-dim`: text.
pub const INK: Color32 = Color32::from_rgb(0xd9, 0xcf, 0xb8);
pub const INK_DIM: Color32 = Color32::from_rgb(0xae, 0xa6, 0x95);

/// The body text's size at a UI scale of 1 (`font-size: 15px`).
pub const TEXT_PX: f32 = 15.0;

/// The "Text size" setting's default: the pixel faces read best a step larger than the web
/// build's 15px.
pub const DEFAULT_TEXT_SCALE: f32 = 1.15;

static TEXT_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The "Text size" setting: how much larger the text of the menus, popups and the front end is
/// drawn, on top of the UI scale (their panels grow with it, as they are measured in `rem`).
pub fn text_scale() -> f32 {
    match TEXT_SCALE.load(std::sync::atomic::Ordering::Relaxed) {
        0 => DEFAULT_TEXT_SCALE,
        bits => f32::from_bits(bits),
    }
}

/// Set the "Text size" (the settings do, at start and when it changes).
pub fn set_text_scale(v: f32) {
    let v = if v.is_finite() && v > 0.2 { v } else { DEFAULT_TEXT_SCALE };
    TEXT_SCALE.store(v.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// `1rem` of the menus, popups and front end at UI scale `ui_scale`: `TEXT_PX` times the UI
/// scale times the text size.
pub fn rem(ui_scale: f32) -> f32 {
    TEXT_PX * ui_scale * text_scale()
}

/// egui's visuals in the web build's colours.
pub fn install(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(INK);
    v.panel_fill = Color32::from_rgb(0x0b, 0x0d, 0x12);
    v.window_fill = PANEL;
    v.window_stroke = egui::Stroke::new(1.0, PANEL_BORDER);
    v.extreme_bg_color = Color32::from_rgb(4, 5, 7);
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(0xa8, 0x94, 0x6c, 60);
    v.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    v.hyperlink_color = GOLD_BRIGHT;
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        for (style, size) in [
            (egui::TextStyle::Body, TEXT_PX),
            (egui::TextStyle::Button, TEXT_PX),
            (egui::TextStyle::Monospace, TEXT_PX),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 22.0),
        ] {
            if let Some(f) = s.text_styles.get_mut(&style) {
                f.size = size;
            }
        }
    });
}
