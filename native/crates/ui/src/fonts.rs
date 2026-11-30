//! The fonts. The look is pixel art (the Crypt look, `crate::crypt`), so the text is a pixel
//! font: Pixelify Sans for the text and the numbers, Silkscreen for titles, nameplates and
//! small capitals. The "Pixel font" setting swaps the text for Tiny5, a harder 5-pixel bitmap
//! face, for players who want the text as blocky as the frames. Crawl's own text screens that line
//! columns up with spaces (the character dump, the help, the CRT screens) keep DejaVu Sans Mono
//! (`fixed`): a proportional face breaks their columns. DejaVu is also every family's fallback,
//! for what the pixel faces lack (box drawing, arrows, the piety stars, other scripts).

use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

/// Titles and nameplates (Silkscreen).
pub fn title() -> FontFamily {
    FontFamily::Name("title".into())
}

/// Small capitals: labels, headings, key caps (Silkscreen).
pub fn caps() -> FontFamily {
    FontFamily::Name("caps".into())
}

/// Small capitals at the heavier weight (Silkscreen Bold).
pub fn caps_bold() -> FontFamily {
    FontFamily::Name("caps-bold".into())
}

/// The text at its bold weight (Pixelify Sans 700; Tiny5 has one weight, so the same).
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Fixed width, for crawl's text that aligns columns with spaces (DejaVu Sans Mono).
pub fn fixed() -> FontFamily {
    FontFamily::Name("fixed".into())
}

/// The face of the text: the "Pixel font" setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFont {
    /// Pixelify Sans: the default, pixel drawn but easy to read at length
    Pixelify,
    /// Tiny5: a strict 5-pixel bitmap face, the setting on
    Tiny5,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

/// The text face installed now.
pub fn current() -> TextFont {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        TextFont::Tiny5
    } else {
        TextFont::Pixelify
    }
}

/// The default fonts on a context.
pub fn install(ctx: &egui::Context) {
    install_with(ctx, current());
}

/// The fonts with this text face. Calling it again with another face swaps it (the settings do,
/// when the player turns the pixel font on or off); with the same face it does nothing, as
/// `set_fonts` rebuilds every glyph atlas.
pub fn set_text_font(ctx: &egui::Context, face: TextFont) {
    if face != current() {
        install_with(ctx, face);
    }
}

fn install_with(ctx: &egui::Context, face: TextFont) {
    CURRENT.store(if face == TextFont::Tiny5 { 1 } else { 0 }, Ordering::Relaxed);
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("dejavu", include_bytes!("../assets/fonts/dejavu-sans-mono-400.ttf"));
    add("dejavu-bold", include_bytes!("../assets/fonts/dejavu-sans-mono-700.ttf"));
    add("pixelify", include_bytes!("../assets/fonts/pixelify-sans-400.ttf"));
    add("pixelify-bold", include_bytes!("../assets/fonts/pixelify-sans-700.ttf"));
    add("tiny5", include_bytes!("../assets/fonts/tiny5-400.ttf"));
    add("silkscreen", include_bytes!("../assets/fonts/silkscreen-400.ttf"));
    add("silkscreen-bold", include_bytes!("../assets/fonts/silkscreen-700.ttf"));
    let (text, text_bold) = match face {
        TextFont::Pixelify => ("pixelify", "pixelify-bold"),
        TextFont::Tiny5 => ("tiny5", "tiny5"),
    };
    // egui's own fallbacks (emoji, symbols) stay last
    let tail = fonts.families[&FontFamily::Proportional].clone();
    let chain = |first: &[&str], back: &str| -> Vec<String> {
        first.iter().map(|s| s.to_string()).chain(std::iter::once(back.to_string())).chain(tail.iter().cloned()).collect()
    };
    fonts.families.insert(FontFamily::Proportional, chain(&[text], "dejavu"));
    fonts.families.insert(FontFamily::Monospace, chain(&[text], "dejavu"));
    fonts.families.insert(bold(), chain(&[text_bold], "dejavu-bold"));
    fonts.families.insert(title(), chain(&["silkscreen"], "dejavu"));
    fonts.families.insert(caps(), chain(&["silkscreen"], "dejavu"));
    fonts.families.insert(caps_bold(), chain(&["silkscreen-bold"], "dejavu-bold"));
    fonts.families.insert(fixed(), chain(&[], "dejavu"));
    ctx.set_fonts(fonts);
}
