//! The fight in the message lines (the port of `combat.ts`): who struck whom, how hard, and who
//! died, for the renderer's `act` to play. Read on each state before the scene it comes with.

use isorun_scene::{Billboard, BillboardKind, Element, Glow, Scene};
use isorun_webtiles::{formatted_string_to_text, GameMessage, Monster};
use once_cell::sync::Lazy;
use regex::Regex;
use std::collections::HashMap;

/// Who acts in a fight: the player, a monster by its client id (the renderer's actor id), or a
/// monster the player cannot see, crawl's "something", on the cell the player struck at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fighter {
    Player,
    Monster(i64),
    Unseen((i32, i32)),
}

/// How hard a blow struck: `tier` is crawl's punctuation (attack.cc
/// `attack_strength_punctuation`), 0 for ".", 1 for "!", 2 for "!!", 3 for "!!!"
/// and more; `amount` is the damage done, when the line says it (" for 7",
/// engine/patches/11-damage-numbers.patch, so only on this device's games).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct BlowStrength {
    pub tier: u32,
    pub amount: Option<u32>,
}

/// What a fight message shows: `Attack` swings `by` at the cell `at`; `Hit`, `Miss`, `Block`
/// and `Death` land on `on`, struck from the cell `from`; a hit says how hard and what it was
/// made of; `Glow` is a spell's mark on `on` that is no blow (a heal, a haste, a slow, a blink).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombatEvent {
    Attack { by: Fighter, at: (i32, i32) },
    Hit { on: Fighter, from: Option<(i32, i32)>, strength: BlowStrength, element: Element },
    Miss { on: Fighter, from: Option<(i32, i32)> },
    Block { on: Fighter, from: Option<(i32, i32)> },
    Death { on: Fighter, from: Option<(i32, i32)> },
    Glow { on: Fighter, glow: Glow },
}

/// "You see the goblin" and the like: verbs before a monster's name that are not blows.
const NOT_BLOWS: &[&str] = &[
    "see",
    "feel",
    "sense",
    "hear",
    "notice",
    "encounter",
    "smell",
    "open",
    "close",
    "are",
    "have",
    "can",
    "cannot",
    "swap",
    "displace",
    "stop",
    "start",
    "begin",
    "finish",
    "pick",
    "drop",
    "enter",
    "leave",
    "reach",
    "reaches",
    "cast",
    "zap",
    "throw",
    "fire",
    "shoot",
    "evoke",
    "pray",
    "pacify",
    "tame",
    "charm",
    "block",
    "heal",
    "beckon",
    "attract",
];
const KILL_VERBS: [&str; 7] = ["kill", "destroy", "slay", "annihilate", "obliterate", "dismember", "demolish"];
const DEATH_ENDINGS: [&str; 17] = [
    "is killed",
    "dies",
    "is destroyed",
    "is blown up",
    "is incinerated",
    "is annihilated",
    "is obliterated",
    "is dismembered",
    "is slain",
    "is consumed",
    "is crushed",
    "is turned to ash",
    "disintegrates",
    "falls apart",
    "collapses",
    "is drowned",
    "is frozen solid",
];
/// The player's blows that are spells, not swings: they strike from afar, with no lunge.
const SPELL_BLOWS: [&str; 5] = ["smite", "drain", "blast", "electrocute", "zap"];
/// How far a melee blow reaches, in king moves: two for a polearm.
const REACH: i32 = 2;
/// How long a monster that left the scene can still be the one a line names, in seconds: the
/// map can drop a monster a frame before the line of its death comes.
const REMEMBER_SECONDS: f64 = 2.0;
/// The most times a line crawl folded ("You hit the orc. x3") plays again.
const MOST_REPEATS: usize = 4;

fn not_blow(verb: &str) -> bool {
    NOT_BLOWS.contains(&verb)
}

static STRUCK_YOU_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^the [\w\s-]+ (?:hits|strikes|burns|freezes|shocks|pierces|engulfs) you\b").unwrap());
static FOR_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r" for (\d+)\b").unwrap());
static NO_DAMAGE_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\bno damage\b").unwrap());
/// The player's blow on a monster out of sight: crawl names it "something" (monster.cc `_str_monam`).
static ON_SOMETHING_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^you (?:\w+ly )?(\w+) something\b").unwrap());
/// A blow on the player from a monster out of sight.
static FROM_SOMETHING_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^something (?:\w+ly )?(\w+) you\b").unwrap());
/// message.cc `message_line::with_repeats`: a line said again and again is sent once, " x3" after it.
static REPEATS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(.*?)\s*\bx(\d+)$").unwrap());
/// A blow the player blocked with no monster named: "You block the arrow." (attack.cc `block_event_string`).
static YOU_BLOCK_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^you block\b").unwrap());
/// Spells and brands that strike the player with no monster named (beam.cc, attack.cc).
static ON_YOU_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"^(?:you are (?:burned|burnt|scorched|frozen|electrocuted|blasted|engulfed|struck by|smitten|splashed with acid|covered in acid)|pain shoots through your body|your mind is blasted|you feel your life force draining away)\b").unwrap()
});
/// The player's own spells and potions that touch the player with no blow (spl-*.cc, potion.cc).
static YOUR_GLOWS: Lazy<[(Regex, Glow); 4]> = Lazy::new(|| {
    [
        (Regex::new(r"^(?:you feel (?:much )?better|you are healed|your wounds heal|you feel (?:a little )?less (?:ill|sick))\b").unwrap(), Glow::Heal),
        (
            Regex::new(r"^(?:you feel (?:quick|yourself speed up|protected|more buoyant|very mighty|mighty|stronger|resistant)|you fade into invisibility|you go berserk)\b").unwrap(),
            Glow::Buff,
        ),
        (Regex::new(r"^(?:you blink|you teleport|your surroundings (?:suddenly seem different|flicker))\b").unwrap(), Glow::Blink),
        (Regex::new(r"^(?:you feel (?:yourself slow down|sluggish|confused|very confused)|you are (?:confused|slowed|paralysed|petrified|frightened))\b").unwrap(), Glow::Debuff),
    ]
});
/// The words that say what a blow was made of, the monsters' names taken out first (a fire giant's
/// club is not fire).
static ELEMENTS: Lazy<[(Regex, Element); 8]> = Lazy::new(|| {
    [
        (Regex::new(r"acid|corro").unwrap(), Element::Acid),
        (Regex::new(r"fire|flame|burn|lava|scorch|sear|melt|incinerat|blaz").unwrap(), Element::Fire),
        (Regex::new(r"cold|frost|freez|froz|chill|\bice\b|icicle|icy").unwrap(), Element::Cold),
        (Regex::new(r"poison|venom").unwrap(), Element::Poison),
        (Regex::new(r"lightning|electr|shock|spark").unwrap(), Element::Electric),
        (Regex::new(r"holy|smit|convuls|divine").unwrap(), Element::Holy),
        (Regex::new(r"drain|negative energy|life force|pain|agony|necro|writhe").unwrap(), Element::Drain),
        (Regex::new(r"magic|mystic|dispel|disrupt|radiation|\bair\b|force").unwrap(), Element::Magic),
    ]
});

/// A monster a line may name: on the scene read, or seen on one a moment ago (`present` false).
#[derive(Clone, Debug)]
struct Candidate {
    id: i64,
    at: (i32, i32),
    names: Vec<String>,
    present: bool,
}

impl Candidate {
    /// The fighter that plays the line: the actor while it is on the scene, else its cell.
    fn fighter(&self) -> Fighter {
        if self.present {
            Fighter::Monster(self.id)
        } else {
            Fighter::Unseen(self.at)
        }
    }
}

/// A monster's name and the patterns a line about it is read with.
struct Named {
    name: String,
    by_player: Regex,
    on_player: Regex,
    at_player: Regex,
    death: Regex,
    struck: Regex,
    blocks: Regex,
    blocked: Regex,
    brand: Regex,
    spells: Vec<(Regex, Element)>,
    glows: Vec<(Regex, Glow)>,
}

impl Named {
    fn new(name: &str) -> Option<Named> {
        let n = format!("(?:the |an? |your )?{}", regex::escape(name));
        let re = |p: String| Regex::new(&p).ok();
        let endings = DEATH_ENDINGS.join("|");
        Some(Named {
            name: name.to_string(),
            by_player: re(format!(r"^you (?:\w+ly )?(\w+) {n}\b"))?,
            on_player: re(format!(r"^{n} (?:\w+ly )?(\w+) you\b"))?,
            at_player: re(format!(r"^{n} \w+s\b.* at you\b"))?,
            death: re(format!(r"^{n} (?:{endings})\b"))?,
            struck: re(format!(r"\b(?:hits|strikes|burns|freezes|shocks|pierces|bites|stings|skewers|engulfs|melts) {n}\b"))?,
            blocks: re(format!(r"^{n} blocks your\b"))?,
            blocked: re(format!(r"^you block {n}(?:'s?)? attack\b"))?,
            // attack.cc `calc_elemental_brand_damage` and the brands' own lines: the blow before it
            // takes its element
            brand: re(format!(r"^(?:you (?:burn|melt|freeze) {n}\b|the .+ (?:burns|melts|freezes) {n}\b|lightning courses through {n}\b|{n} convulses\b)"))?,
            spells: vec![
                (re(format!(r"^the (?:confined |open )?air twists around(?: weakly| violently)? and strikes {n}\b"))?, Element::Magic),
                (re(format!(r"^flames lash {n}\b"))?, Element::Fire),
                (re(format!(r"^{n} seems to burn from within\b"))?, Element::Fire),
                (re(format!(r"^you (?:draw life force from|vampirically drain|drain) {n}\b"))?, Element::Drain),
                (re(format!(r"^{n} (?:is|are) drained\b"))?, Element::Drain),
                (re(format!(r"^{n} (?:writhes in agony|convulses)\b"))?, Element::Drain),
                (re(format!(r"^{n} (?:is|are) struck by an? (?:arc of lightning|electric surge)\b"))?, Element::Electric),
                (re(format!(r"^the electricity discharges through {n}\b"))?, Element::Electric),
                (re(format!(r"^{n} (?:is|are) (?:blasted with magical radiation|dispelled|blasted by disruptive energy)\b"))?, Element::Magic),
            ],
            glows: vec![
                (
                    re(format!(
                        r"^{n} (?:is|are|looks?|seems?|appears?) (?:confused|mesmerised|paralysed|petrified|blinded|dazzled|bewildered|slowed|drowsy|frightened|to slow down)\b"
                    ))?,
                    Glow::Debuff,
                ),
                (re(format!(r"^{n} (?:falls? asleep|stops? moving|suddenly stops? moving|begins? to turn to stone)\b"))?, Glow::Debuff),
                (re(format!(r"^{n} (?:seems to speed up|goes berserk|looks (?:stronger|more resilient)|fades? into invisibility)\b"))?, Glow::Buff),
                (re(format!(r"^{n} (?:is|are|looks?) (?:healed|healthier|better)\b"))?, Glow::Heal),
                (re(format!(r"^{n} (?:blinks|teleports)\b"))?, Glow::Blink),
                (re(format!(r"^you (?:heal|restore|revitalise) {n}\b"))?, Glow::Heal),
                (re(format!(r"^you (?:beckon|attract) {n}\b"))?, Glow::Blink),
            ],
        })
    }
}

/// Reads the fight out of the message lines as they come, keeping what one read leaves for the
/// next: the monsters seen a moment ago, and how many blows each monster struck this turn.
#[derive(Default)]
pub struct CombatReader {
    seen: HashMap<i64, (Candidate, f64)>,
    blows: HashMap<i64, (Option<i64>, u32)>,
}

/// What one read has settled so far, so a later sentence of it plays on the same monster.
#[derive(Default)]
struct ReadMemory {
    /// the monster the player hit last, by its name
    hit_by_player: HashMap<String, Candidate>,
    /// the monsters a death line already took
    slain: Vec<i64>,
}

impl CombatReader {
    /// The fight the message lines describe, in the order they were written:
    /// the player's blows and kills ("You hit the goblin.", "You kill the
    /// goblin!"), a monster's blows on the player ("The goblin hits you."), and
    /// deaths and hits from anywhere ("The goblin is killed!", "The dart hits the
    /// goblin."), blocks, the brands' and the spells' elements, and the spells that are no blow.
    /// A monster is found on the scene by the name the server gave it; a line that names no
    /// monster in view (nor one seen there a moment ago) shows nothing. Of several of one name,
    /// the player's blow goes to the one on the cell the player `struck` at, a monster's blow on
    /// the player to one within reach that struck least this turn, a death to the one the player
    /// hit, else the nearest. `monsters` gives a monster's plural by its id (the map's monsters).
    /// A monster out of sight is crawl's "something": the player's blow on it lands on `struck`,
    /// the cell the player last struck or stepped at (none: it shows nothing), and its blow on the
    /// player comes from nowhere in particular.
    pub fn read(&mut self, lines: &[GameMessage], scene: &Scene, monsters: &HashMap<i64, Monster>, struck: Option<(i32, i32)>, now: f64) -> Vec<CombatEvent> {
        let mut candidates: Vec<Candidate> = scene
            .billboards
            .iter()
            .filter(|b| b.kind == BillboardKind::Monster && b.ref_id.is_some())
            .map(|b| Candidate { id: b.ref_id.unwrap_or(0), at: (b.x, b.y), names: monster_names(b, monsters), present: true })
            .collect();
        self.seen.retain(|_, (_, t)| now - *t <= REMEMBER_SECONDS);
        for (c, _) in self.seen.values() {
            if !candidates.iter().any(|p| p.id == c.id) {
                candidates.push(Candidate { present: false, ..c.clone() });
            }
        }
        for c in candidates.iter().filter(|c| c.present) {
            self.seen.insert(c.id, (c.clone(), now));
        }
        if lines.is_empty() {
            return Vec::new();
        }
        let mut names: Vec<&str> = Vec::new();
        for c in &candidates {
            for n in &c.names {
                if !names.contains(&n.as_str()) {
                    names.push(n);
                }
            }
        }
        names.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
        let named: Vec<Named> = names.iter().filter_map(|n| Named::new(n)).collect();
        let mut memory = ReadMemory::default();
        let mut events = Vec::new();
        for line in lines {
            let mut said: Vec<CombatEvent> = Vec::new();
            for sentence in sentences(&formatted_string_to_text(&line.text)) {
                let lower = sentence.to_lowercase();
                let (s, times) = match REPEATS_RE.captures(&lower) {
                    Some(c) => (c[1].to_string(), c[2].parse::<usize>().unwrap_or(1).clamp(1, MOST_REPEATS)),
                    None => (lower.clone(), 1),
                };
                // " x3" on a sentence of its own repeats the sentence before it
                if s.is_empty() {
                    for _ in 1..times {
                        events.extend(said.iter().copied());
                    }
                    continue;
                }
                let from = events.len();
                self.sentence(&s, line.turn, scene, &candidates, &named, struck, &mut memory, &mut events);
                said = events[from..].to_vec();
                for _ in 1..times {
                    events.extend(said.iter().copied());
                }
            }
        }
        events
    }

    #[allow(clippy::too_many_arguments)]
    fn sentence(
        &mut self,
        s: &str,
        turn: Option<i64>,
        scene: &Scene,
        candidates: &[Candidate],
        named: &[Named],
        struck: Option<(i32, i32)>,
        memory: &mut ReadMemory,
        events: &mut Vec<CombatEvent>,
    ) {
        let player = scene.player;
        if let Some(verb) = ON_SOMETHING_RE.captures(s).map(|c| c[1].to_string()).filter(|v| !not_blow(v)) {
            if let Some(at) = struck {
                if king_moves(at, player) <= REACH {
                    events.push(CombatEvent::Attack { by: Fighter::Player, at });
                }
                let on = Fighter::Unseen(at);
                events.push(if KILL_VERBS.contains(&verb.as_str()) {
                    CombatEvent::Death { on, from: Some(player) }
                } else if verb == "miss" {
                    CombatEvent::Miss { on, from: Some(player) }
                } else {
                    CombatEvent::Hit { on, from: Some(player), strength: blow_strength(s), element: element_of(s, &[]) }
                });
            }
            return;
        }
        if let Some(verb) = FROM_SOMETHING_RE.captures(s).map(|c| c[1].to_string()).filter(|v| !not_blow(v)) {
            events.push(if verb.starts_with("miss") {
                CombatEvent::Miss { on: Fighter::Player, from: None }
            } else {
                CombatEvent::Hit { on: Fighter::Player, from: None, strength: blow_strength(s), element: element_of(s, &[]) }
            });
            return;
        }
        if let Some(glow) = YOUR_GLOWS.iter().find(|(re, _)| re.is_match(s)).map(|(_, g)| *g) {
            events.push(CombatEvent::Glow { on: Fighter::Player, glow });
            return;
        }
        if ON_YOU_RE.is_match(s) {
            let element = element_of(s, &[]);
            // "You are electrocuted!" after a blow is that blow's brand
            if !fold_brand(events, Fighter::Player, element) {
                events.push(CombatEvent::Hit { on: Fighter::Player, from: None, strength: blow_strength(s), element });
            }
            return;
        }
        let names: Vec<&str> = named.iter().map(|n| n.name.as_str()).collect();
        if STRUCK_YOU_RE.is_match(s) && !names.iter().any(|name| s.starts_with(&format!("the {name} "))) {
            events.push(CombatEvent::Hit { on: Fighter::Player, from: None, strength: blow_strength(s), element: element_of(s, &[]) });
            return;
        }
        if YOU_BLOCK_RE.is_match(s) && !named.iter().any(|n| s.contains(n.name.as_str())) {
            events.push(CombatEvent::Block { on: Fighter::Player, from: None });
            return;
        }
        for n in named {
            if !s.contains(n.name.as_str()) {
                continue;
            }
            let list: Vec<&Candidate> = candidates.iter().filter(|c| c.names.contains(&n.name) && !memory.slain.contains(&c.id)).collect();
            if list.is_empty() {
                continue;
            }
            let element = element_of(s, &names);
            if n.blocked.is_match(s) {
                let c = self.striker(&list, player, turn);
                events.push(CombatEvent::Attack { by: c.fighter(), at: player });
                events.push(CombatEvent::Block { on: Fighter::Player, from: Some(c.at) });
                return;
            }
            if n.blocks.is_match(s) {
                let c = player_target(&list, struck, memory, &n.name, player);
                if king_moves(c.at, player) <= REACH {
                    events.push(CombatEvent::Attack { by: Fighter::Player, at: c.at });
                }
                events.push(CombatEvent::Block { on: c.fighter(), from: Some(player) });
                return;
            }
            if n.brand.is_match(s) {
                let c = player_target(&list, struck, memory, &n.name, player);
                if !fold_brand(events, c.fighter(), element) {
                    events.push(CombatEvent::Hit { on: c.fighter(), from: None, strength: blow_strength(s), element });
                }
                return;
            }
            if let Some(element) = n.spells.iter().find(|(re, _)| re.is_match(s)).map(|(_, e)| *e) {
                let c = player_target(&list, struck, memory, &n.name, player);
                events.push(CombatEvent::Hit { on: c.fighter(), from: None, strength: blow_strength(s), element });
                return;
            }
            if let Some(glow) = n.glows.iter().find(|(re, _)| re.is_match(s)).map(|(_, g)| *g) {
                let c = nearest(&list, player);
                events.push(CombatEvent::Glow { on: c.fighter(), glow });
                return;
            }
            let blow = n.by_player.captures(s).map(|c| c[1].to_string());
            if let Some(verb) = blow.filter(|v| !not_blow(v)) {
                let c = player_target(&list, struck, memory, &n.name, player).clone();
                let on = c.fighter();
                if KILL_VERBS.contains(&verb.as_str()) {
                    if c.present && king_moves(c.at, player) <= REACH {
                        events.push(CombatEvent::Attack { by: Fighter::Player, at: c.at });
                    }
                    events.push(CombatEvent::Death { on, from: Some(player) });
                    memory.slain.push(c.id);
                    return;
                }
                let spell = SPELL_BLOWS.contains(&verb.as_str());
                if !spell && c.present && king_moves(c.at, player) <= REACH {
                    events.push(CombatEvent::Attack { by: Fighter::Player, at: c.at });
                }
                if verb == "miss" {
                    events.push(CombatEvent::Miss { on, from: Some(player) });
                } else {
                    let element = if spell && element == Element::Physical { Element::Magic } else { element };
                    events.push(CombatEvent::Hit { on, from: if spell { None } else { Some(player) }, strength: blow_strength(s), element });
                }
                memory.hit_by_player.insert(n.name.clone(), c);
                return;
            }
            let struck_you = n.on_player.captures(s).map(|c| c[1].to_string());
            if let Some(verb) = struck_you.filter(|v| !not_blow(v)) {
                let c = self.striker(&list, player, turn);
                events.push(CombatEvent::Attack { by: c.fighter(), at: player });
                if verb.starts_with("miss") {
                    events.push(CombatEvent::Miss { on: Fighter::Player, from: Some(c.at) });
                } else {
                    events.push(CombatEvent::Hit { on: Fighter::Player, from: Some(c.at), strength: blow_strength(s), element });
                }
                return;
            }
            if n.at_player.is_match(s) {
                let c = nearest(&list, player);
                events.push(CombatEvent::Attack { by: c.fighter(), at: player });
                return;
            }
            if n.death.is_match(s) {
                let c = memory
                    .hit_by_player
                    .get(&n.name)
                    .filter(|c| !memory.slain.contains(&c.id))
                    .cloned()
                    .unwrap_or_else(|| player_target(&list, struck, memory, &n.name, player).clone());
                events.push(CombatEvent::Death { on: c.fighter(), from: None });
                memory.slain.push(c.id);
                return;
            }
            if !s.starts_with("you ") && n.struck.is_match(s) {
                let c = player_target(&list, struck, memory, &n.name, player);
                events.push(CombatEvent::Hit { on: c.fighter(), from: None, strength: blow_strength(s), element });
                return;
            }
        }
    }

    /// Which of several monsters of one name struck the player: one within reach, the one that
    /// struck least this turn, else the nearest (polished-crawl's `meleePair`: crawl's line names
    /// no attacker, so a pack's blows go round the pack).
    fn striker<'a>(&mut self, list: &[&'a Candidate], player: (i32, i32), turn: Option<i64>) -> &'a Candidate {
        let close: Vec<&Candidate> = list.iter().copied().filter(|c| c.present && king_moves(c.at, player) <= REACH).collect();
        if close.is_empty() {
            return nearest(list, player);
        }
        let blows = |c: &Candidate| self.blows.get(&c.id).filter(|(t, _)| *t == turn).map_or(0, |(_, n)| *n);
        let c = close.iter().copied().min_by_key(|c| (blows(c), king_moves(c.at, player), c.id)).unwrap_or(close[0]);
        let n = blows(c) + 1;
        self.blows.insert(c.id, (turn, n));
        c
    }
}

/// The fight the message lines describe, read with nothing kept from an earlier read (see
/// [`CombatReader::read`]).
pub fn combat_events(lines: &[GameMessage], scene: &Scene, monsters: &HashMap<i64, Monster>, unseen: Option<(i32, i32)>) -> Vec<CombatEvent> {
    CombatReader::default().read(lines, scene, monsters, unseen, 0.0)
}

/// Which of several monsters of one name the player's blow, brand or spell went to: the one on
/// the cell struck at, the one hit last, else the nearest; one on the scene before one seen a
/// moment ago.
fn player_target<'a>(list: &[&'a Candidate], struck: Option<(i32, i32)>, memory: &ReadMemory, name: &str, player: (i32, i32)) -> &'a Candidate {
    if let Some(c) = list.iter().find(|c| Some(c.at) == struck) {
        return c;
    }
    if let Some(c) = memory.hit_by_player.get(name).and_then(|h| list.iter().find(|c| c.id == h.id)) {
        return c;
    }
    nearest(list, player)
}

/// The nearest to the player, those on the scene first.
fn nearest<'a>(list: &[&'a Candidate], player: (i32, i32)) -> &'a Candidate {
    list.iter().copied().min_by_key(|c| (!c.present, king_moves(c.at, player), c.id)).unwrap_or(list[0])
}

/// A brand's line after its blow ("You burn the orc!"): the last hit on `on` takes the element.
/// False when there was no such hit.
fn fold_brand(events: &mut [CombatEvent], on: Fighter, element: Element) -> bool {
    for e in events.iter_mut().rev() {
        if let CombatEvent::Hit { on: o, element: el, .. } = e {
            if *o == on {
                *el = element;
                return true;
            }
        }
    }
    false
}

/// What the blow a sentence tells of was made of, from its words with the monsters' `names` taken
/// out.
fn element_of(sentence: &str, names: &[&str]) -> Element {
    let mut s = sentence.to_string();
    for n in names {
        s = s.replace(n, "");
    }
    ELEMENTS.iter().find(|(re, _)| re.is_match(&s)).map_or(Element::Physical, |(_, e)| *e)
}

/// How hard the blow a sentence tells of struck: its "!"s, and the damage when it says " for 7".
fn blow_strength(sentence: &str) -> BlowStrength {
    let tier = sentence.chars().rev().take_while(|&c| c == '!').count() as u32;
    if NO_DAMAGE_RE.is_match(sentence) {
        return BlowStrength { tier, amount: Some(0) };
    }
    BlowStrength { tier, amount: FOR_RE.captures(sentence).and_then(|c| c[1].parse().ok()) }
}

/// Where the monster with this client id stands on the scene, if it is in view.
pub fn monster_cell(scene: &Scene, id: i64) -> Option<(i32, i32)> {
    scene.billboards.iter().find(|b| b.kind == BillboardKind::Monster && b.ref_id == Some(id)).map(|b| (b.x, b.y))
}

/// The names a message may call the monster by, lower case: its name and its plural.
fn monster_names(b: &Billboard, monsters: &HashMap<i64, Monster>) -> Vec<String> {
    let mon = b.ref_id.and_then(|id| monsters.get(&id));
    let mut out = Vec::new();
    let name = mon.map(|m| m.name.clone()).filter(|n| !n.is_empty()).or_else(|| b.name.clone());
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        out.push(n.to_lowercase());
    }
    if let Some(p) = mon.and_then(|m| m.plural.clone()).filter(|p| !p.is_empty()) {
        out.push(p.to_lowercase());
    }
    out
}

fn king_moves(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

/// The text split after each `.`, `!` or `?` that whitespace follows.
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?') && chars.peek().is_some_and(|n| n.is_whitespace()) {
            while chars.peek().is_some_and(|n| n.is_whitespace()) {
                chars.next();
            }
            out.push(std::mem::take(&mut cur));
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// The lines the game sent after the line numbered `last_seq` (game.ts `linesSince`): every line
/// carries its place in all the lines sent (`GameMessage::seq`), so a line rolled back, a line
/// equal to an older one or a log the cap shortened never makes old lines new again.
pub fn lines_since(lines: &[GameMessage], last_seq: u64) -> Vec<&GameMessage> {
    let first = lines.partition_point(|l| l.seq <= last_seq);
    lines[first..].iter().collect()
}
