//! The Crypt look: pixel art for every frame, button, bar and key cap of the UI, in a dark and
//! serious palette (bone text, oxblood for the one action that matters and for danger, tarnished
//! brass for the selection). It replaced the web build's gold-on-brown gradients, which read as
//! generic: one warm gradient, a gold hairline and a glow on every surface, so nothing had
//! priority. The design is the "Crypt" board of the UI directions canvas.
//!
//! Every surface is a small texture drawn at a whole number of screen pixels per art pixel
//! (`art_px`), so the pixels stay square and sharp, and no surface has a gradient, a radius or a
//! soft shadow:
//!
//! - brick (32 × 32, tiled) behind windows; grained stone (16 × 16, tiled) on buttons, a darker
//!   grain when selected, an oxblood grain on the primary action;
//! - a 24 × 24 iron frame cut at 8 (a nine-slice: corners as they are, edges repeated) with brass
//!   rivets;
//! - a notched iron nameplate (24 × 16, a three-slice) for window titles, a skull (11 × 10) at
//!   each end;
//! - 8 × 8 fills for the health, magic and experience bars.
//!
//! The textures are drawn here in code from a seeded generator, not loaded from files: they are a
//! few hundred pixels each, and the code says how each is made.

use egui::{pos2, vec2, Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, Stroke, TextureHandle, TextureOptions};
use std::sync::Arc;

/// The palette. Text on brick or wells is `BONE` (or `BONE_DIM` for what matters less, still
/// 4.5:1 on the brick).
pub mod colour {
    use egui::Color32;
    const fn hex(v: u32) -> Color32 {
        Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
    /// behind everything
    pub const VOID: Color32 = hex(0x08090a);
    /// the one-art-pixel outline around frames, buttons and key caps
    pub const OUTLINE: Color32 = hex(0x050506);
    /// a recessed well: lists, slots, bars' tracks, the minimap
    pub const WELL: Color32 = hex(0x121315);
    pub const WELL_DARK: Color32 = hex(0x08090a);
    pub const WELL_LIGHT: Color32 = hex(0x34363b);
    /// the brick's middle tone (what shows before the texture is up)
    pub const BRICK: Color32 = hex(0x232529);
    pub const BUTTON: Color32 = hex(0x34363c);
    pub const BUTTON_LIGHT: Color32 = hex(0x53565d);
    pub const BUTTON_DARK: Color32 = hex(0x141517);
    pub const SELECTED: Color32 = hex(0x1b1c20);
    pub const QUIET: Color32 = hex(0x1d1f22);
    pub const IRON: Color32 = hex(0x43464d);
    pub const IRON_EDGE: Color32 = hex(0x6a6e76);
    /// the selection, the cursor, the target
    pub const BRASS: Color32 = hex(0xa8946c);
    pub const BRASS_BRIGHT: Color32 = hex(0xd1bd8f);
    /// text
    pub const BONE: Color32 = hex(0xd9cfb8);
    pub const BONE_BRIGHT: Color32 = hex(0xe8dcc0);
    pub const BONE_DIM: Color32 = hex(0xaea695);
    /// text on a button the game does not recommend: flat, but still readable
    pub const QUIET_TEXT: Color32 = hex(0xa39b8a);
    /// a key cap: worn bone, its letter in `WELL`
    pub const KEY: Color32 = hex(0xa39a86);
    /// the one action that matters now, and danger
    pub const OXBLOOD: Color32 = hex(0x5e1410);
    pub const OXBLOOD_LIGHT: Color32 = hex(0x8e2a20);
    pub const OXBLOOD_DARK: Color32 = hex(0x2a0807);
    pub const EMBER: Color32 = hex(0xb8402f);
    /// red text that reads on the brick (danger, the advanced species)
    pub const DANGER_TEXT: Color32 = hex(0xd96a58);
    pub const BLOOD: Color32 = hex(0x8e1c16);
    pub const MANA: Color32 = hex(0x2b4a8f);
    pub const XP: Color32 = hex(0x6f8048);
}

use colour::*;

// ------------------------------------------------------------------------------- the textures

/// A small deterministic generator, so the art is the same on every run and platform.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[((self.f() * xs.len() as f32) as usize).min(xs.len() - 1)]
    }
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

struct Art {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

impl Art {
    fn new(w: usize, h: usize) -> Art {
        Art { w, h, px: vec![Color32::TRANSPARENT; w * h] }
    }
    fn set(&mut self, x: usize, y: usize, c: Color32) {
        self.px[y * self.w + x] = c;
    }
    fn get(&self, x: usize, y: usize) -> Color32 {
        self.px[y * self.w + x]
    }
    fn image(&self) -> ColorImage {
        ColorImage::new([self.w, self.h], self.px.clone())
    }
}

/// Bricks: four courses of 8, bricks 16 long, every other course offset by half a brick; each
/// brick one of three tones, lit on its top and left, shaded on its bottom and right, speckled;
/// one crack.
fn bricks(tones: [u32; 3], mortar: u32, hi: u32, lo: u32, seed: u64) -> Art {
    let mut r = Rng::new(seed);
    let tones = tones.map(hex);
    let (mortar, hi, lo) = (hex(mortar), hex(hi), hex(lo));
    let mut a = Art::new(32, 32);
    for course in 0..4 {
        let off = if course % 2 == 0 { 0 } else { 8 };
        for brick in 0..3 {
            let x0 = (brick * 16 + off) % 32;
            let tone = r.pick(&tones);
            for yy in 0..8 {
                for dx in 0..16 {
                    let (x, y) = ((x0 + dx) % 32, course * 8 + yy);
                    let c = if yy == 7 || dx == 15 {
                        mortar
                    } else if yy == 0 || dx == 0 {
                        if r.f() < 0.7 {
                            hi
                        } else {
                            tone
                        }
                    } else if yy == 6 || dx == 14 {
                        lo
                    } else if r.f() < 0.08 {
                        lo
                    } else if r.f() < 0.15 {
                        r.pick(&tones)
                    } else {
                        tone
                    };
                    a.set(x, y, c);
                }
            }
        }
    }
    let (mut x, mut y) = (21i32, 10usize);
    for _ in 0..7 {
        a.set(x as usize, y, mortar);
        y += 1;
        x = (x + r.pick(&[-1, 0, 1])).clamp(0, 31);
    }
    a
}

/// A 16 × 16 grain: three tones and a few dark specks.
fn grain(tones: [u32; 3], dark: u32, seed: u64) -> Art {
    let mut r = Rng::new(seed);
    let (t, k) = (tones.map(hex), hex(dark));
    let mut a = Art::new(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            let c = if r.f() < 0.06 { k } else { r.pick(&[t[0], t[0], t[0], t[1], t[2]]) };
            a.set(x, y, c);
        }
    }
    a
}

/// The iron frame, 24 × 24, cut at 8: an outline, a lit top-left edge and a shaded bottom-right
/// one, mottled iron, an inner outline, brass rivets in the corners; the middle is clear (the
/// window's brick shows through).
fn frame_art() -> Art {
    let mut r = Rng::new(4);
    let (o, h, i, j, d) = (hex(0x050506), hex(0x6a6e76), hex(0x43464d), hex(0x3a3d43), hex(0x202226));
    let (rv, rv_dark) = (hex(0xa8946c), hex(0x5e5038));
    let mut a = Art::new(24, 24);
    for y in 0..24 {
        for x in 0..24 {
            let edge = x.min(y).min(23 - x).min(23 - y);
            let c = match edge {
                0 => o,
                1 => {
                    if x + y < 23 {
                        h
                    } else {
                        d
                    }
                }
                2..=6 => {
                    if r.f() > 0.1 {
                        r.pick(&[i, i, j])
                    } else {
                        d
                    }
                }
                7 => o,
                _ => Color32::TRANSPARENT,
            };
            a.set(x, y, c);
        }
    }
    for y in 2..22 {
        for x in 2..22 {
            let c = a.get(x, y);
            if (c == i || c == j) && (x > 16 || y > 16) {
                a.set(x, y, if r.f() > 0.3 { j } else { d });
            }
        }
    }
    for (cx, cy) in [(2, 2), (18, 2), (2, 18), (18, 18)] {
        for dy in 0..4 {
            for dx in 0..4 {
                a.set(
                    cx + dx,
                    cy + dy,
                    if dx == 3 || dy == 3 {
                        o
                    } else if dx + dy < 2 {
                        rv
                    } else {
                        rv_dark
                    },
                );
            }
        }
    }
    a
}

/// The nameplate, 24 × 16 cut at 8 across: notched ends with a rivet each, a mottled iron middle.
fn plaque_art() -> Art {
    let mut r = Rng::new(5);
    let (o, h, i, j, d) = (hex(0x050506), hex(0x5b5f66), hex(0x2c2e33), hex(0x26282c), hex(0x141517));
    let (rv, rv_dark) = (hex(0xa8946c), hex(0x5e5038));
    let mut a = Art::new(24, 16);
    for y in 0..16 {
        for x in 0..24 {
            let notch = (y as f32 - 7.5).abs() - 3.5;
            let from_end = if x < 8 {
                x as f32
            } else if x > 15 {
                (23 - x) as f32
            } else {
                99.0
            };
            if from_end < notch {
                continue;
            }
            let border = y == 0 || y == 15 || from_end <= notch + 1.0;
            let c = if border {
                o
            } else if y == 1 {
                h
            } else if y == 14 {
                d
            } else {
                r.pick(&[i, i, j])
            };
            a.set(x, y, c);
        }
    }
    for cx in [4, 18] {
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            a.set(cx + dx, 7 + dy, if dx + dy == 0 { rv } else { rv_dark });
        }
    }
    a
}

/// A skull, 11 × 10: bone, shaded on its right, with dark red in the eyes.
fn skull_art() -> Art {
    const ROWS: [&str; 10] =
        ["...ooooo...", "..oXXXXXo..", ".oXXXXXXXo.", ".oXeeXeeXo.", ".oXeeXeeXo.", ".oXXXoXXxo.", "..oXXXXxo..", "...oXoXo...", "...oXXxo...", "....ooo...."];
    let mut a = Art::new(11, 10);
    for (y, row) in ROWS.iter().enumerate() {
        for (x, ch) in row.chars().enumerate() {
            let c = match ch {
                'X' => hex(0xd9cfb8),
                'x' => hex(0x9a9282),
                'o' => hex(0x050506),
                'e' => hex(0x3a0b09),
                _ => continue,
            };
            a.set(x, y, c);
        }
    }
    a
}

/// A bar's fill, 8 × 8: a lit top, a mottled middle, a shaded foot.
fn fill(base: u32, hi: u32, lo: u32, dark: u32, seed: u64) -> Art {
    let mut r = Rng::new(seed);
    let (a_, h, l, k) = (hex(base), hex(hi), hex(lo), hex(dark));
    let mut a = Art::new(8, 8);
    for y in 0..8 {
        for x in 0..8 {
            let c = match y {
                0 => h,
                1 => {
                    if (x + y) % 2 == 1 {
                        h
                    } else {
                        a_
                    }
                }
                6 => l,
                7 => k,
                _ => {
                    if r.f() < 0.12 {
                        l
                    } else {
                        a_
                    }
                }
            };
            a.set(x, y, c);
        }
    }
    a
}

/// The textures, uploaded once per context.
pub struct Kit {
    pub brick: TextureHandle,
    pub grain: TextureHandle,
    pub grain_selected: TextureHandle,
    pub oxblood: TextureHandle,
    pub blood: TextureHandle,
    pub mana: TextureHandle,
    pub xp: TextureHandle,
    pub frame: TextureHandle,
    pub plaque: TextureHandle,
    pub skull: TextureHandle,
}

impl Kit {
    /// The context's kit, made on first use.
    pub fn get(ctx: &Context) -> Arc<Kit> {
        let id = egui::Id::unique("isorun-crypt-kit");
        if let Some(k) = ctx.data(|d| d.get_temp::<Arc<Kit>>(id)) {
            return k;
        }
        let tiled = TextureOptions::NEAREST_REPEAT;
        let clamp = TextureOptions::NEAREST;
        let load = |name: &str, a: Art, o: TextureOptions| ctx.load_texture(format!("crypt-{name}"), a.image(), o);
        let kit = Arc::new(Kit {
            // quiet bricks: the mortar and the edges only a few steps off the stone, so the courses read
            // as stone and not as lines across the text over them
            brick: load("brick", bricks([0x232529, 0x222428, 0x25272b], 0x18191c, 0x2a2c30, 0x1e1f23, 1), tiled),
            grain: load("grain", grain([0x34363c, 0x313339, 0x383a40], 0x2a2b30, 12), tiled),
            grain_selected: load("grain-selected", grain([0x1b1c20, 0x191a1d, 0x1e1f23], 0x141517, 13), tiled),
            oxblood: load("oxblood", grain([0x5e1410, 0x581310, 0x661712], 0x480f0c, 14), tiled),
            blood: load("blood", fill(0x8e1c16, 0xc0392b, 0x6a130f, 0x3a0b09, 6), tiled),
            mana: load("mana", fill(0x2b4a8f, 0x4a73c4, 0x1f3870, 0x101d3d, 7), tiled),
            xp: load("xp", fill(0x6f8048, 0x9aae6a, 0x56643a, 0x2c331d, 8), tiled),
            frame: load("frame", frame_art(), clamp),
            plaque: load("plaque", plaque_art(), clamp),
            skull: load("skull", skull_art(), clamp),
        });
        ctx.data_mut(|d| d.insert_temp(id, kit.clone()));
        kit
    }
}

// ------------------------------------------------------------------------------ the painters

/// The size of one art pixel in points: two at a UI scale of 1, rounded to whole screen pixels
/// so every art pixel is the same size and sharp.
pub fn art_px(ctx: &Context, scale: f32) -> f32 {
    let ppp = ctx.pixels_per_point();
    (2.0 * scale * ppp).round().max(1.0) / ppp
}

/// A texture repeated over `rect` at `tile` points a tile, anchored at `anchor` (a window's
/// corner, so its bricks move with it).
pub fn tiled(p: &Painter, tex: &TextureHandle, rect: Rect, tile: f32, anchor: Pos2) {
    let uv = Rect::from_min_max(
        pos2((rect.min.x - anchor.x) / tile, (rect.min.y - anchor.y) / tile),
        pos2((rect.max.x - anchor.x) / tile, (rect.max.y - anchor.y) / tile),
    );
    let mut m = Mesh::with_texture(tex.id());
    m.add_rect_with_uv(rect, uv, Color32::WHITE);
    p.add(m);
}

/// A run of `src` (in texture UV) repeated along `dst` horizontally (`along_x`) or vertically,
/// each copy `step` points long, the last one cut short.
fn repeat(m: &mut Mesh, dst: Rect, src: Rect, step: f32, along_x: bool) {
    let len = if along_x { dst.width() } else { dst.height() };
    let mut at = 0.0;
    while at < len - 0.01 {
        let l = step.min(len - at);
        let k = l / step;
        let (d, s) = if along_x {
            (
                Rect::from_min_size(pos2(dst.min.x + at, dst.min.y), vec2(l, dst.height())),
                Rect::from_min_max(src.min, pos2(src.min.x + src.width() * k, src.max.y)),
            )
        } else {
            (
                Rect::from_min_size(pos2(dst.min.x, dst.min.y + at), vec2(dst.width(), l)),
                Rect::from_min_max(src.min, pos2(src.max.x, src.min.y + src.height() * k)),
            )
        };
        m.add_rect_with_uv(d, s, Color32::WHITE);
        at += step;
    }
}

/// A nine-slice: the texture's corners drawn as they are at `px` points an art pixel, its edges
/// and middle repeated (not stretched, which would smear the pixels). `cut` is the slice in art
/// pixels; `middle` draws the centre too.
pub fn nine(p: &Painter, tex: &TextureHandle, rect: Rect, cut: f32, px: f32, middle: bool) {
    let [w, h] = tex.size();
    let (w, h) = (w as f32, h as f32);
    let (u0, u1, v0, v1) = (cut / w, 1.0 - cut / w, cut / h, 1.0 - cut / h);
    let c = (cut * px).min(rect.width() / 2.0).min(rect.height() / 2.0);
    let (x0, x1, x2, x3) = (rect.min.x, rect.min.x + c, rect.max.x - c, rect.max.x);
    let (y0, y1, y2, y3) = (rect.min.y, rect.min.y + c, rect.max.y - c, rect.max.y);
    let mut m = Mesh::with_texture(tex.id());
    let r = |a: f32, b: f32, cc: f32, d: f32| Rect::from_min_max(pos2(a, b), pos2(cc, d));
    // corners
    m.add_rect_with_uv(r(x0, y0, x1, y1), r(0.0, 0.0, u0, v0), Color32::WHITE);
    m.add_rect_with_uv(r(x2, y0, x3, y1), r(u1, 0.0, 1.0, v0), Color32::WHITE);
    m.add_rect_with_uv(r(x0, y2, x1, y3), r(0.0, v1, u0, 1.0), Color32::WHITE);
    m.add_rect_with_uv(r(x2, y2, x3, y3), r(u1, v1, 1.0, 1.0), Color32::WHITE);
    let step_x = (w - 2.0 * cut) * px;
    let step_y = (h - 2.0 * cut) * px;
    // edges
    repeat(&mut m, r(x1, y0, x2, y1), r(u0, 0.0, u1, v0), step_x, true);
    repeat(&mut m, r(x1, y2, x2, y3), r(u0, v1, u1, 1.0), step_x, true);
    repeat(&mut m, r(x0, y1, x1, y2), r(0.0, v0, u0, v1), step_y, false);
    repeat(&mut m, r(x2, y1, x3, y2), r(u1, v0, 1.0, v1), step_y, false);
    if middle {
        let mut y = y1;
        while y < y2 - 0.01 {
            let l = step_y.min(y2 - y);
            let row = r(x1, y, x2, y + l);
            repeat(&mut m, row, r(u0, v0, u1, v0 + (v1 - v0) * l / step_y), step_x, true);
            y += step_y;
        }
    }
    p.add(m);
}

/// A bevel: `light` on the top and left, `dark` on the bottom and right, `w` points thick,
/// inside `rect`.
pub fn bevel(p: &Painter, rect: Rect, w: f32, light: Color32, dark: Color32) {
    p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + w)), 0.0, light);
    p.rect_filled(Rect::from_min_max(pos2(rect.min.x, rect.min.y + w), pos2(rect.min.x + w, rect.max.y)), 0.0, light);
    p.rect_filled(Rect::from_min_max(pos2(rect.min.x + w, rect.max.y - w), rect.max), 0.0, dark);
    p.rect_filled(Rect::from_min_max(pos2(rect.max.x - w, rect.min.y), pos2(rect.max.x, rect.max.y - w)), 0.0, dark);
}

/// A square ring `w` points thick just outside `rect`.
pub fn ring(p: &Painter, rect: Rect, w: f32, c: Color32) {
    p.rect_stroke(rect.expand(w / 2.0), 0.0, Stroke::new(w, c), egui::StrokeKind::Middle);
}

/// The hard shadow under a window or a raised piece: the shape again, offset down and right, no
/// blur (pieces sit on the world like sprites).
pub fn hard_shadow(p: &Painter, rect: Rect, offset: f32) {
    p.rect_filled(rect.translate(vec2(offset, offset)), 0.0, Color32::from_black_alpha(150));
}

/// The frame's border width in points: 8 art pixels.
pub fn frame_width(px: f32) -> f32 {
    8.0 * px
}

/// A window: its hard shadow, brick inside, the iron frame around. The content goes inside
/// `rect.shrink(frame_width(px))`.
pub fn window(p: &Painter, rect: Rect, px: f32) {
    let kit = Kit::get(p.ctx());
    hard_shadow(p, rect, 4.0 * px);
    let inner = rect.shrink(frame_width(px) - px);
    p.rect_filled(inner, 0.0, BRICK);
    tiled(p, &kit.brick, inner, 32.0 * px, rect.min);
    nine(p, &kit.frame, rect, 8.0, px, false);
}

/// A window whose content was laid out in `rect` with a thin border in mind (crawl's popups and
/// menus): the brick fills `rect` and the iron frame goes around it, its inner outline on `rect`'s
/// edge, so the content keeps all of its room.
pub fn window_around(p: &Painter, rect: Rect, px: f32) {
    let kit = Kit::get(p.ctx());
    let outer = rect.expand(7.0 * px);
    hard_shadow(p, outer, 4.0 * px);
    p.rect_filled(rect, 0.0, BRICK);
    tiled(p, &kit.brick, rect, 32.0 * px, rect.min);
    nine(p, &kit.frame, outer, 8.0, px, false);
}

/// A panel without the iron: brick in an outline, for smaller pieces (a tooltip, a card).
pub fn slab(p: &Painter, rect: Rect, px: f32) {
    let kit = Kit::get(p.ctx());
    hard_shadow(p, rect, 3.0 * px);
    p.rect_filled(rect, 0.0, BRICK);
    tiled(p, &kit.brick, rect, 32.0 * px, rect.min);
    bevel(p, rect, px, IRON_EDGE, hex(0x202226));
    ring(p, rect, px, OUTLINE);
}

/// The nameplate's height in points.
pub fn plaque_height(px: f32) -> f32 {
    16.0 * px
}

/// A nameplate across `rect` (its height is `plaque_height`); with `skulls`, a skull sits just
/// inside each end. Returns the room left for the title between them.
pub fn plaque(p: &Painter, rect: Rect, px: f32, skulls: bool) -> Rect {
    let kit = Kit::get(p.ctx());
    let mut m = Mesh::with_texture(kit.plaque.id());
    let cap = 8.0 * px;
    let (l, r) = (1.0 / 3.0, 2.0 / 3.0);
    m.add_rect_with_uv(Rect::from_min_size(rect.min, vec2(cap, rect.height())), Rect::from_min_max(pos2(0.0, 0.0), pos2(l, 1.0)), Color32::WHITE);
    m.add_rect_with_uv(Rect::from_min_max(pos2(rect.max.x - cap, rect.min.y), rect.max), Rect::from_min_max(pos2(r, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    repeat(
        &mut m,
        Rect::from_min_max(pos2(rect.min.x + cap, rect.min.y), pos2(rect.max.x - cap, rect.max.y)),
        Rect::from_min_max(pos2(l, 0.0), pos2(r, 1.0)),
        cap,
        true,
    );
    p.add(m);
    let mut room = rect.shrink2(vec2(cap, 0.0));
    if skulls {
        let s = vec2(11.0, 10.0) * px;
        let y = rect.center().y - s.y / 2.0;
        for x in [room.min.x + px, room.max.x - s.x - px] {
            p.image(kit.skull.id(), Rect::from_min_size(pos2(x, y), s), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        room = room.shrink2(vec2(s.x + 3.0 * px, 0.0));
    }
    room
}

/// The width a nameplate needs around a title `text_w` points wide.
pub fn plaque_width(text_w: f32, px: f32, skulls: bool) -> f32 {
    text_w + 2.0 * 8.0 * px + 4.0 * px + if skulls { 2.0 * (11.0 + 3.0) * px } else { 0.0 }
}

/// A recessed well: dark on its top and left, lit on its bottom and right.
pub fn well(p: &Painter, rect: Rect, px: f32) {
    p.rect_filled(rect, 0.0, WELL);
    bevel(p, rect, px, WELL_DARK, WELL_LIGHT);
}

/// How a button looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// raised grained stone
    Normal,
    /// the pointer over it: the same, its lit edge brighter
    Hover,
    /// pressed in, darker grain, a brass ring: the selection, the pad's cursor
    Selected,
    /// flat and quieter, still readable: what the game does not recommend
    Quiet,
    /// oxblood: the one action that matters now
    Primary,
    /// oxblood with its edge smouldering (two steps, slow): the action is due
    PrimaryDue,
}

impl Button {
    /// Its text colour.
    pub fn text(self) -> Color32 {
        match self {
            Button::Normal | Button::Hover => BONE,
            Button::Selected => BONE_BRIGHT,
            Button::Quiet => QUIET_TEXT,
            Button::Primary | Button::PrimaryDue => hex(0xead9c0),
        }
    }
}

/// A button's face. `time` (seconds) drives the smoulder of `PrimaryDue`, which asks for the
/// next frame.
pub fn button(p: &Painter, rect: Rect, look: Button, px: f32, time: f64) {
    let kit = Kit::get(p.ctx());
    let b = px;
    match look {
        Button::Normal | Button::Hover => {
            p.rect_filled(rect, 0.0, BUTTON);
            tiled(p, &kit.grain, rect, 16.0 * px, rect.min);
            let light = if look == Button::Hover { hex(0x6e7179) } else { BUTTON_LIGHT };
            bevel(p, rect, b, light, BUTTON_DARK);
            ring(p, rect, px, OUTLINE);
        }
        Button::Selected => {
            p.rect_filled(rect, 0.0, SELECTED);
            tiled(p, &kit.grain_selected, rect, 16.0 * px, rect.min);
            bevel(p, rect, b, hex(0x0b0c0e), hex(0x3c3e44));
            ring(p, rect, px, OUTLINE);
            ring(p, rect.expand(px), px, BRASS);
        }
        Button::Quiet => {
            p.rect_filled(rect, 0.0, QUIET);
            ring(p, rect, px, OUTLINE);
        }
        Button::Primary | Button::PrimaryDue => {
            p.rect_filled(rect, 0.0, OXBLOOD);
            tiled(p, &kit.oxblood, rect, 16.0 * px, rect.min);
            let lit = look == Button::PrimaryDue && (time / 1.2).fract() >= 0.5;
            if look == Button::PrimaryDue {
                let wait = 0.6 - (time % 0.6);
                p.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.02)));
            }
            bevel(p, rect, b, if lit { EMBER } else { OXBLOOD_LIGHT }, OXBLOOD_DARK);
            ring(p, rect, px, OUTLINE);
        }
    }
}

/// Which fill a bar has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Blood,
    Mana,
    Xp,
}

/// A bar: a well, filled `frac` of its width with the textured fill. `flicker` (health under a
/// third) brightens the fill every other 0.4 s.
pub fn bar(p: &Painter, rect: Rect, fill: Fill, frac: f32, px: f32, flicker: Option<f64>) {
    let kit = Kit::get(p.ctx());
    well(p, rect, px);
    let inner = rect.shrink(px);
    let w = inner.width() * frac.clamp(0.0, 1.0);
    if w <= 0.0 {
        return;
    }
    let tex = match fill {
        Fill::Blood => &kit.blood,
        Fill::Mana => &kit.mana,
        Fill::Xp => &kit.xp,
    };
    let filled = Rect::from_min_size(inner.min, vec2(w, inner.height()));
    // the fill's 8 rows over the bar's height, whole art pixels where it can
    let tile = (inner.height() / 8.0).max(px * 0.5) * 8.0;
    let tile = if inner.height() >= 8.0 * px { tile } else { inner.height() };
    tiled(p, tex, filled, tile, inner.min);
    if let Some(t) = flicker {
        if (t / 0.4).fract() >= 0.5 {
            p.rect_filled(filled, 0.0, Color32::from_white_alpha(46));
        }
        p.ctx().request_repaint_after(std::time::Duration::from_secs_f64(0.2));
    }
}

/// A key cap's face around `rect` (the caller lays the letter in `WELL` over it): worn bone, an
/// outline, and a foot one art pixel deeper, like a key.
pub fn keycap(p: &Painter, rect: Rect, px: f32, lit: bool) {
    p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y + 1.5 * px)).expand(px * 0.5), 0.0, OUTLINE);
    p.rect_filled(rect, 0.0, if lit { BRASS_BRIGHT } else { KEY });
}

/// Text with a hard shadow two points down and right (anything drawn over the world).
pub fn shadowed(p: &Painter, pos: Pos2, galley: Arc<egui::Galley>, c: Color32, px: f32) {
    p.galley_with_override_text_color(pos + vec2(px, px), galley.clone(), Color32::BLACK);
    p.galley_with_override_text_color(pos, galley, c);
}

/// Text over stone: the galley in its own colours (`fallback` where it has none) on a hard dark
/// shadow one point down and right, so its strokes stand off the bricks behind.
pub fn ink(p: &Painter, pos: Pos2, galley: Arc<egui::Galley>, fallback: Color32) {
    p.galley_with_override_text_color(pos + vec2(1.0, 1.0), galley.clone(), Color32::from_black_alpha(200));
    p.galley(pos, galley, fallback);
}

/// A shape of art pixels in `rect` (square): `inside(dx, dy, r)` says whether the pixel whose
/// centre is (dx, dy) art pixels from the middle is in a shape of radius `r`; the shape's edge
/// pixels are outlined and its upper left is lit, its lower right shaded.
fn pixel_shape(p: &Painter, rect: Rect, px: f32, fill: Color32, light: Color32, shade: Color32, inside: impl Fn(f32, f32, f32) -> bool) {
    let n = (rect.width() / px).round().max(5.0) as i32;
    let r = n as f32 / 2.0;
    let origin = rect.center() - vec2(r, r) * px;
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 + 0.5 - r, y as f32 + 0.5 - r);
            if !inside(dx, dy, r) {
                continue;
            }
            let edge = !inside(dx - 1.0, dy, r) || !inside(dx + 1.0, dy, r) || !inside(dx, dy - 1.0, r) || !inside(dx, dy + 1.0, r);
            let c = if edge {
                OUTLINE
            } else if !inside(dx - 2.0, dy, r) && dx < 0.0 || !inside(dx, dy - 2.0, r) && dy < 0.0 {
                light
            } else if !inside(dx + 2.0, dy, r) && dx > 0.0 || !inside(dx, dy + 2.0, r) && dy > 0.0 {
                shade
            } else {
                fill
            };
            p.rect_filled(Rect::from_min_size(origin + vec2(x as f32, y as f32) * px, vec2(px, px)), 0.0, c);
        }
    }
}

/// A gold coin of art pixels in `rect`.
pub fn coin(p: &Painter, rect: Rect, px: f32) {
    pixel_shape(p, rect, px, BRASS, BRASS_BRIGHT, hex(0x6e5e3f), |dx, dy, r| dx * dx + dy * dy <= r * r);
}

/// A lozenge (a square on its point) of art pixels in `rect`, `fill` lit and shaded at its edges.
pub fn lozenge(p: &Painter, rect: Rect, px: f32, fill: Color32, light: Color32, shade: Color32) {
    pixel_shape(p, rect, px, fill, light, shade, |dx, dy, r| dx.abs() + dy.abs() <= r);
}

/// Paints with `paint` under what the layer drew since `at` (a `Shape::Noop` the caller added
/// before its contents): for a panel whose size is known only once its contents are laid out.
pub fn underlay(p: &Painter, at: egui::layers::ShapeIdx, paint: impl FnOnce(&Painter)) {
    let layer = p.layer_id();
    let start = p.ctx().graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
    paint(p);
    p.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        let end = list.next_idx().0;
        let shapes: Vec<egui::Shape> = list.all_entries().skip(start).map(|c| c.shape.clone()).collect();
        for i in start..end {
            list.reset_shape(egui::layers::ShapeIdx(i));
        }
        list.set(at, p.clip_rect(), egui::Shape::Vec(shapes));
    });
}

/// The pixel cursor (▶) at `at`, its tip pointing right, `px` points an art pixel.
pub fn cursor(p: &Painter, at: Pos2, px: f32) {
    for (i, h) in [7.0f32, 5.0, 3.0, 1.0].iter().enumerate() {
        let x = at.x + i as f32 * px;
        let y = at.y - h * px / 2.0;
        p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(px, h * px)), 0.0, BRASS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_art_is_the_same_every_run() {
        let (a, b) = (bricks([1, 2, 3], 4, 5, 6, 1), bricks([1, 2, 3], 4, 5, 6, 1));
        assert_eq!(a.px, b.px);
        assert_eq!(frame_art().px.len(), 24 * 24);
        // the frame's middle is clear, its corners are not
        let f = frame_art();
        assert_eq!(f.get(12, 12), Color32::TRANSPARENT);
        assert_ne!(f.get(0, 0), Color32::TRANSPARENT);
        // the plaque's notched ends are clear at the corners
        assert_eq!(plaque_art().get(0, 0), Color32::TRANSPARENT);
        assert_ne!(plaque_art().get(12, 8), Color32::TRANSPARENT);
    }
}
