//! The exclamation mark over the player while crawl waits on a `--more--` (polished-crawl's
//! `.more-cue`): a white bar over a gold dot, outlined in black, that pops up when the wait
//! starts and stays until the server goes on, so a stopped explore shows why at the character.

use crate::paint::{hex, C};
use egui::{pos2, vec2, Painter, Pos2, Shape, Stroke};

/// `more-cue-in`: how long the pop takes, in seconds.
const POP_SECS: f64 = 0.26;
/// The mark's size in units of a cell's width on the screen over `CELL_UNITS`: the bar, the gap
/// under it and the dot, so it keeps to the sprite at every zoom.
const BAR: (f32, f32) = (7.0, 11.0);
const GAP: f32 = 2.0;
const DOT: f32 = 4.0;
/// How far over the head (the renderer's `screen_of`) the mark's foot stands: clear of a sprite
/// a cell tall.
const LIFT: f32 = 10.0;
const CELL_UNITS: f32 = 15.0;

#[derive(Default)]
pub struct MoreCue {
    since: Option<f64>,
}

impl MoreCue {
    /// Draw the mark over `head` while `waiting`; `cell` is how wide a cell is there on the screen.
    pub fn paint(&mut self, painter: &Painter, now: f64, waiting: bool, head: Option<Pos2>, cell: f32) {
        if !waiting {
            self.since = None;
            return;
        }
        let since = *self.since.get_or_insert(now);
        let Some(head) = head else { return };
        let age = now - since;
        let (lift, sx, sy, alpha) = pop_at((age / POP_SECS) as f32);
        if age < POP_SECS {
            painter.ctx().request_repaint();
        }
        let k = cell / CELL_UNITS;
        let foot = head + vec2(0.0, -(LIFT - lift) * k);
        let at = |x: f32, y: f32| pos2(foot.x + x * sx * k, foot.y - y * sy * k);
        let (w, h) = BAR;
        let top = h + GAP + DOT;
        let bar =
            vec![at(-w / 2.0 + 1.0, top), at(w / 2.0 - 1.0, top), at(w / 2.0, top - 1.0), at(1.5, DOT + GAP), at(-1.5, DOT + GAP), at(-w / 2.0, top - 1.0)];
        let dot = egui::Rect::from_min_max(at(-DOT / 2.0, DOT), at(DOT / 2.0, 0.0));
        let dot_top = egui::Rect::from_min_max(dot.min, pos2(dot.max.x, dot.min.y + dot.height() * 0.25));
        let fade = |c: C| c.alpha(alpha).to_color32();
        let outline = Stroke::new(k, fade(hex(0x000000)));
        painter.add(Shape::convex_polygon(bar, fade(hex(0xffffff)), outline));
        painter.rect(dot, k * 0.5, fade(hex(0xc9a04a)), outline, egui::StrokeKind::Outside);
        painter.rect_filled(dot_top, k * 0.5, fade(hex(0xffe08a)));
    }
}

/// `more-cue-in`'s keyframes at `t` (0..1, past 1 at rest): the rise in units, the width and
/// height scale and the opacity.
fn pop_at(t: f32) -> (f32, f32, f32, f32) {
    let ease = |x: f32| crate::dock::cubic_bezier((0.2, 0.75, 0.25, 1.0), x.clamp(0.0, 1.0));
    let lerp = |a: f32, b: f32, k: f32| a + (b - a) * k;
    if t >= 1.0 {
        return (0.0, 1.0, 1.0, 1.0);
    }
    if t < 0.6 {
        let k = ease(t / 0.6);
        return (lerp(-5.0, 2.0, k), lerp(0.6, 1.08, k), lerp(0.55, 1.13, k), k);
    }
    let k = ease((t - 0.6) / 0.4);
    (lerp(2.0, 0.0, k), lerp(1.08, 1.0, k), lerp(1.13, 1.0, k), 1.0)
}

#[cfg(test)]
mod tests {
    use super::pop_at;

    #[test]
    fn the_pop_ends_at_rest() {
        assert!(pop_at(0.0).3 < 1e-6);
        assert_eq!(pop_at(1.0), (0.0, 1.0, 1.0, 1.0));
        assert_eq!(pop_at(5.0), (0.0, 1.0, 1.0, 1.0));
    }
}
