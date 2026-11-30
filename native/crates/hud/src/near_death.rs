//! The red at the edges of the view when a blow leaves the player near death (polished-crawl's
//! `near-death.ts`): crawl washes the whole view red when the hit points fall low (`flash_view`
//! for `UA_HP`), which the isometric view does not draw. Each blow that leaves the hit points at
//! or under `LOW` of the most swells the red in, holds it and lets it fade over a few seconds; a
//! new level, a change of the most (berserk, a form, a level) or death puts it out.

use egui::{epaint::Vertex, Color32, Mesh, Painter, Rect};

const LOW: f64 = 0.3;
const ATTACK: f64 = 0.16;
const HOLD: f64 = 0.6;
const FADE: f64 = 5.6;
/// Blows closer together than this swell the red once.
const AGAIN: f64 = 0.6;
/// How far in from the view's edges the red reaches, as a share of its shorter side.
const REACH: f32 = 0.22;
/// The red at the very edge, at its strongest.
const EDGE: (u8, u8, u8, f32) = (150, 8, 8, 0.6);

#[derive(Clone, Debug, PartialEq)]
struct Health {
    hp: i64,
    max: i64,
    place: String,
}

#[derive(Default)]
pub struct NearDeath {
    previous: Option<Health>,
    born: Option<f64>,
    start: f32,
}

impl NearDeath {
    /// The hit points as the server has them now, on `place`; `now` in seconds.
    pub fn observe(&mut self, hp: i64, max: i64, place: &str, now: f64) {
        let next = Health { hp, max, place: place.to_string() };
        if let Some(prev) = &self.previous {
            if next.place != prev.place || hp <= 0 || max <= 0 {
                self.clear();
            } else if prev.max == max && hp < prev.hp && hp as f64 / max as f64 <= LOW && self.born.is_none_or(|b| now - b >= AGAIN) {
                self.start = self.opacity(now);
                self.born = Some(now);
            }
        }
        self.previous = Some(next);
    }

    pub fn clear(&mut self) {
        self.born = None;
        self.start = 0.0;
    }

    /// How strong the red is at `now`, 0 to 1.
    pub fn opacity(&self, now: f64) -> f32 {
        let Some(born) = self.born else { return 0.0 };
        let age = now - born;
        if !(0.0..FADE).contains(&age) {
            return 0.0;
        }
        if age < ATTACK {
            let t = (age / ATTACK) as f32;
            return self.start + (1.0 - self.start) * t * t * (3.0 - 2.0 * t);
        }
        let fade_from = ATTACK + HOLD;
        if age < fade_from {
            return 1.0;
        }
        (1.0 - ((age - fade_from) / (FADE - fade_from)) as f32).powi(2)
    }

    /// The red over the edges of `view`.
    pub fn paint(&mut self, painter: &Painter, view: Rect, now: f64) {
        let opacity = self.opacity(now);
        if opacity <= 0.0 {
            if self.born.is_some_and(|b| now - b >= FADE) {
                self.born = None;
            }
            return;
        }
        painter.ctx().request_repaint();
        let (r, g, b, a) = EDGE;
        let reach = view.width().min(view.height()) * REACH;
        painter.add(edge_mesh(view, reach, |k| Color32::from_rgba_unmultiplied(r, g, b, (a * opacity * k * 255.0) as u8)));
    }
}

/// How strong the red is at each ring, from the edge in: the share of the reach, the share of the red.
const RINGS: [(f32, f32); 5] = [(0.0, 1.0), (0.15, 0.62), (0.35, 0.3), (0.6, 0.1), (1.0, 0.0)];

/// Rings from the edge of `view` in to `reach`, each `colour` of its share of the red, so the red
/// fades in a curve and not in a straight ramp.
fn edge_mesh(view: Rect, reach: f32, colour: impl Fn(f32) -> Color32) -> Mesh {
    let mut mesh = Mesh::default();
    let corners = |r: Rect| [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()];
    for (at, strength) in RINGS {
        let ring = view.shrink(reach * at);
        for pos in corners(ring) {
            mesh.vertices.push(Vertex { pos, uv: egui::epaint::WHITE_UV, color: colour(strength) });
        }
    }
    for ring in 0..RINGS.len() as u32 - 1 {
        let (o, n) = (ring * 4, ring * 4 + 4);
        for i in 0..4u32 {
            let j = (i + 1) % 4;
            mesh.add_triangle(o + i, o + j, n + j);
            mesh.add_triangle(o + i, n + j, n + i);
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::NearDeath;

    #[test]
    fn a_blow_into_the_last_third_swells_the_red_and_lets_it_fade() {
        let mut n = NearDeath::default();
        n.observe(20, 20, "D:1", 0.0);
        n.observe(10, 20, "D:1", 1.0);
        assert_eq!(n.opacity(1.5), 0.0);
        n.observe(5, 20, "D:1", 2.0);
        assert!(n.opacity(2.5) == 1.0);
        assert!(n.opacity(6.0) > 0.0 && n.opacity(6.0) < 1.0);
        assert_eq!(n.opacity(8.0), 0.0);
    }

    #[test]
    fn healing_a_new_level_or_a_new_most_is_no_blow() {
        let mut n = NearDeath::default();
        n.observe(5, 20, "D:1", 0.0);
        n.observe(6, 20, "D:1", 1.0);
        n.observe(5, 30, "D:1", 2.0);
        assert_eq!(n.opacity(2.1), 0.0);
        n.observe(4, 30, "D:1", 3.0);
        n.observe(4, 30, "D:2", 3.05);
        assert_eq!(n.opacity(3.1), 0.0);
    }
}
