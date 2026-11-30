//! The HUD's look: the colours of `dock.css :root` and `styles.css`, its fonts (Cinzel's weights
//! as the dock sets them), the `--hu` unit (hud-unit.ts) and the compact window (touch.ts), and
//! text laid out the way CSS sets it (letter spacing, small capitals' uppercase, line height).

use crate::paint::{hex, C};
use egui::{Color32, FontFamily, FontId};
use std::sync::Arc;

// The web build's names, in the Crypt look's colours (isorun_ui::crypt::colour): the gold and
// bronze became tarnished brass, the ink bone, the warm iron a cold one, the danger oxblood's
// readable red.
pub const TRIM: C = hex(0xa8946c);
pub const TRIM_DARK: C = hex(0x3a3226);
pub const IRON_DEEP: C = hex(0x08090a);
pub const IRON: C = hex(0x121315);
pub const IRON_LINE: C = hex(0x2c2e33);
pub const BRONZE: C = hex(0x8f8068);
pub const BRONZE_DIM: C = hex(0x3c3e44);
pub const BRONZE_BRIGHT: C = hex(0xd1bd8f);
pub const BETTER: C = hex(0x8fbf5a);
pub const WORSE: C = hex(0xd96a58);
pub const GOLD: C = hex(0xd1bd8f);
pub const GOLD_BRIGHT: C = hex(0xe8dcc0);
pub const INK: C = hex(0xd9cfb8);
pub const INK_DIM: C = hex(0x8f887a);
pub const DANGER: C = hex(0xd96a58);

/// The sixteen terminal colours (`--color-N`).
pub fn term(i: i64) -> C {
    C::from_color32(isorun_ui::text::TERM_COLOURS[(i & 15) as usize])
}

/// The colour classes the stats pane names (styles.css), the CSS named colours of the rc's
/// `hp_colour` and friends among them.
pub fn class_colour(cls: &str) -> Option<C> {
    Some(match cls {
        "degenerated_stat" => term(14),
        "zero_stat" => term(12),
        "boosted_stat" | "boosted_defense" => term(9),
        "degenerated_defense" => term(4),
        "colour_black" => hex(0x000000),
        "colour_blue" => hex(0x0000ff),
        "colour_green" => hex(0x008000),
        "colour_cyan" => hex(0x00ffff),
        "colour_red" => hex(0xff0000),
        "colour_magenta" => hex(0xff00ff),
        "colour_brown" => hex(0xa52a2a),
        "colour_lightgray" | "colour_lightgrey" => hex(0xd3d3d3),
        "colour_darkgray" | "colour_darkgrey" => hex(0xa9a9a9),
        "colour_lightblue" => hex(0xadd8e6),
        "colour_lightgreen" => hex(0x90ee90),
        "colour_lightcyan" => hex(0xe0ffff),
        "colour_lightred" => hex(0xee9090),
        "colour_lightmagenta" => hex(0xee90ee),
        "colour_yellow" => hex(0xffff00),
        "colour_white" => hex(0xffffff),
        _ => return None,
    })
}

/// A font as the HUD names it. The names are the web build's (Cinzel's weights for the small
/// capitals, Grenze for titles); the faces are the pixel look's now (isorun-ui `fonts`): the text
/// face for `Mono`, Silkscreen for the capitals and titles, its bold for the heavy weights.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// the text face, regular
    Mono,
    /// the text face at 700
    MonoBold,
    /// small capitals at 400, 600, 700, 900
    Caps400,
    Caps600,
    Caps700,
    Caps900,
    /// titles
    Title,
}

pub fn family(face: Face) -> FontFamily {
    match face {
        Face::Mono => FontFamily::Monospace,
        Face::MonoBold => isorun_ui::fonts::bold(),
        Face::Caps400 | Face::Caps600 => isorun_ui::fonts::caps(),
        Face::Caps700 | Face::Caps900 => isorun_ui::fonts::caps_bold(),
        Face::Title => isorun_ui::fonts::title(),
    }
}

pub fn font(face: Face, size: f32) -> FontId {
    FontId::new(size, family(face))
}

/// The HUD's faces are isorun-ui's: installed with them (before the first frame the context's
/// fonts cannot be asked what they hold, so this sets them rather than checks).
pub fn install_fonts(ctx: &egui::Context) {
    isorun_ui::fonts::install(ctx);
}

/// The HUD's fonts are there (a `set_fonts` from elsewhere would drop them): put them back if not.
pub fn ensure_fonts(ctx: &egui::Context) {
    let there = ctx.fonts(|f| f.definitions().families.contains_key(&isorun_ui::fonts::caps_bold()));
    if !there {
        isorun_ui::fonts::install(ctx);
    }
}

/// hud-unit.ts: the web build's reference screen, and the unit's bounds
const REFERENCE_HEIGHT: f32 = 1080.0;
const REFERENCE_WIDTH: f32 = 1700.0;
const MIN_UNIT: f32 = 0.75;
const MAX_UNIT: f32 = 1.6;

/// `--hu`: 1 point at 1080 lines, more on a taller window, times the UI scale (hud-unit.ts
/// `hudUnit`); the dock and its screens are sized in it.
pub fn hud_unit(screen: egui::Vec2, ui_scale: f32) -> f32 {
    let fit = (screen.y / REFERENCE_HEIGHT).min(screen.x / REFERENCE_WIDTH);
    ui_scale * fit.clamp(MIN_UNIT, MAX_UNIT)
}

/// touch.ts: a window under 900 × 560 gets the compact dock
pub fn compact_window(screen: egui::Vec2) -> bool {
    screen.x < 900.0 || screen.y < 560.0
}

/// The "Minimap" setting on a window this size: Auto hides it on the compact window (a phone's,
/// where a map in the corner covers a good part of a small view, and the level map is a tap
/// away), and shows it on a bigger one; On and Off are what they say.
pub fn minimap_shown(setting: &str, screen: egui::Vec2) -> bool {
    match setting {
        "on" => true,
        "off" => false,
        _ => !compact_window(screen),
    }
}

/// The minimap's cell on a window this size, from the "Minimap tile size" setting `cell`, which
/// is meant at the reference 1600 x 1000 window: on a smaller one the cell shrinks with it (to no
/// less than 0.6 of it), so a 1024 x 768 window shows the same tiles in a map of about 250 points
/// rather than the 380 that took a third of its width.
pub fn minimap_cell(cell: u32, screen: egui::Vec2) -> u32 {
    let fit = (screen.x / 1600.0).min(screen.y / 1000.0).clamp(0.6, 1.0);
    ((cell.max(1) as f32 * fit).round() as u32).max(4)
}

pub fn landscape_window(screen: egui::Vec2) -> bool {
    screen.x > screen.y
}

/// Text set as CSS sets it: one face and size, letter spacing in em, an optional wrap width.
#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    pub face: Face,
    pub size: f32,
    /// `letter-spacing` in em
    pub spacing: f32,
    pub colour: Color32,
    /// `line-height` as a multiple of the size; None for the font's own
    pub line: Option<f32>,
    pub upper: bool,
}

impl TextStyle {
    pub fn new(face: Face, size: f32, colour: C) -> TextStyle {
        TextStyle { face, size, spacing: 0.0, colour: colour.to_color32(), line: None, upper: false }
    }
    pub fn spacing(mut self, em: f32) -> Self {
        self.spacing = em;
        self
    }
    pub fn line(mut self, k: f32) -> Self {
        self.line = Some(k);
        self
    }
    pub fn upper(mut self) -> Self {
        self.upper = true;
        self
    }
    pub fn colour(mut self, c: Color32) -> Self {
        self.colour = c;
        self
    }

    pub fn format(&self) -> egui::TextFormat {
        egui::TextFormat {
            font_id: font(self.face, self.size),
            color: self.colour,
            extra_letter_spacing: self.spacing * self.size,
            line_height: self.line.map(|k| k * self.size),
            ..Default::default()
        }
    }

    /// The text laid out, wrapped at `wrap` when given.
    pub fn galley(&self, ctx: &egui::Context, text: &str, wrap: Option<f32>) -> Arc<egui::Galley> {
        let mut job = egui::text::LayoutJob::default();
        let t = if self.upper { text.to_uppercase() } else { text.to_string() };
        job.append(&t, 0.0, self.format());
        if let Some(w) = wrap {
            job.wrap.max_width = w;
        }
        ctx.fonts_mut(|f| f.layout_job(job))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_follows_the_window() {
        assert_eq!(hud_unit(egui::vec2(1700.0, 1080.0), 1.0), 1.0);
        assert!((hud_unit(egui::vec2(1600.0, 1000.0), 1.0) - 1000.0 / 1080.0).abs() < 1e-6);
        assert_eq!(hud_unit(egui::vec2(800.0, 400.0), 1.0), 0.75);
        assert_eq!(hud_unit(egui::vec2(5120.0, 2880.0), 1.0), 1.6);
        assert!(compact_window(egui::vec2(844.0, 390.0)));
        assert!(!compact_window(egui::vec2(1600.0, 1000.0)));
    }

    #[test]
    fn minimap_setting() {
        let (phone, tilted, desk) = (egui::vec2(412.0, 915.0), egui::vec2(915.0, 412.0), egui::vec2(1600.0, 1000.0));
        assert!(!minimap_shown("auto", phone) && !minimap_shown("auto", tilted) && minimap_shown("auto", desk));
        assert!(minimap_shown("on", phone) && !minimap_shown("off", desk));
        // the setting's cell at the reference window, smaller on a mid-size one, never under 0.6 of it
        assert_eq!(minimap_cell(20, desk), 20);
        assert_eq!(minimap_cell(20, egui::vec2(2560.0, 1440.0)), 20);
        assert_eq!(minimap_cell(20, egui::vec2(1024.0, 768.0)), 13);
        assert_eq!(minimap_cell(20, phone), 12);
    }
}
