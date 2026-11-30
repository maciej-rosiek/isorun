//! Whether Explore would only say again that there is nowhere left to go (polished-crawl's
//! `warnings.ts` `ExploreDone`). Crawl says so when an explore finds no target (travel.cc
//! `_explore_find_target_square`): "Done exploring.", or "Partly explored, …" for a door it will
//! not open, a transporter, or a place or an item out of reach, both on MSGCH_PLAIN. Explore heads
//! for ground never seen and the items it is greedy for, so the word holds until the level could
//! offer either: another level, ground the map did not have (a door opened onto it, a magic map),
//! or an item where none lay. The dock then offers the stairs down in Explore's place; `o` still
//! goes to crawl, which has the last word.

use isorun_scene::{BillboardKind, CellKind, Scene};
use isorun_webtiles::{formatted_string_to_text, GameState, Msgch};
use std::collections::HashSet;

/// What the level offered an explore when crawl said there was nothing left.
#[derive(Clone, Debug, PartialEq)]
struct Said {
    place: String,
    revision: u64,
    known: usize,
    items: HashSet<(i32, i32)>,
}

#[derive(Default)]
pub struct ExploreDone {
    last_seq: u64,
    said: Option<Said>,
}

impl ExploreDone {
    /// Read the lines new since the last call and the scene; whether the level is explored.
    pub fn update(&mut self, st: &GameState, scene: &Scene) -> bool {
        let fresh = st.messages.lines.iter().filter(|l| l.seq > self.last_seq);
        let done = fresh.filter(|l| l.channel == Some(Msgch::PLAIN)).any(|l| says_done(&formatted_string_to_text(&l.text)));
        self.last_seq = st.messages.last_seq;
        // the level map looks at another level, which says nothing of this one
        if !scene.player_on_level {
            return self.said.is_some();
        }
        let place = format!("{}:{}", st.player.place, st.player.depth);
        if done {
            let (known, items) = explorable(scene);
            self.said = Some(Said { place, revision: scene.revision, known, items });
        } else if let Some(said) = self.said.as_mut().filter(|s| s.revision != scene.revision) {
            let (known, items) = explorable(scene);
            if place != said.place || known > said.known || items.iter().any(|i| !said.items.contains(i)) {
                self.said = None;
            } else {
                said.revision = scene.revision;
            }
        }
        self.said.is_some()
    }
}

fn says_done(text: &str) -> bool {
    text.split_inclusive(['.', '!', '?']).map(str::trim).any(|s| s == "Done exploring." || s.starts_with("Partly explored, "))
}

/// What an explore could head for: how many cells the map has, and where items lie.
fn explorable(scene: &Scene) -> (usize, HashSet<(i32, i32)>) {
    let known = scene.cells.values().filter(|c| c.kind != CellKind::Unknown).count();
    let items = scene.billboards.iter().filter(|b| b.kind == BillboardKind::Item && !b.scenery).map(|b| (b.x, b.y)).collect();
    (known, items)
}

#[cfg(test)]
mod tests {
    use super::ExploreDone;
    use isorun_scene::{Billboard, BillboardKind, CellKind, Scene, SceneCell};
    use isorun_webtiles::{initial_state, reduce, GameState};
    use serde_json::json;

    fn say(st: &mut GameState, text: &str) {
        reduce(st, &json!({"msg": "msgs", "messages": [{"text": text, "turn": 1, "channel": 0}]}));
    }

    fn level(cells: i32) -> Scene {
        let mut s = Scene { player_on_level: true, revision: cells as u64, ..Default::default() };
        for x in 0..cells {
            s.cells.insert(isorun_scene::cell_key(x, 0), SceneCell { x, y: 0, kind: CellKind::Floor, ..Default::default() });
        }
        s
    }

    #[test]
    fn done_exploring_holds_until_the_level_offers_more() {
        let mut st = initial_state();
        let mut e = ExploreDone::default();
        assert!(!e.update(&st, &level(3)));
        say(&mut st, "Done exploring.");
        assert!(e.update(&st, &level(3)));
        // a step: the same ground
        let mut moved = level(3);
        moved.revision = 99;
        assert!(e.update(&st, &moved));
        // a door opened onto more
        assert!(!e.update(&st, &level(4)));
    }

    #[test]
    fn partly_explored_and_a_new_item_or_level() {
        let mut st = initial_state();
        let mut e = ExploreDone::default();
        say(&mut st, "Partly explored, there are unexplored places behind a closed door.");
        assert!(e.update(&st, &level(3)));
        let mut item = level(3);
        item.revision = 7;
        item.billboards.push(Billboard::new(1, 0, 0, BillboardKind::Item, 1.0));
        assert!(!e.update(&st, &item));
        say(&mut st, "Done exploring.");
        assert!(e.update(&st, &level(3)));
        st.player.depth = 2;
        let mut below = level(3);
        below.revision = 8;
        assert!(!e.update(&st, &below));
    }
}
