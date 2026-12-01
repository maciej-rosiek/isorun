//! An account's morgues (the port of Orbrun's `morgues.ts`): the file crawl writes as each game
//! ends (end.cc, `morgue-<name>-<date>-<time>.txt`), read back as a list of games.
//!
//! A server publishes them in the account's morgue directory, beside its `.where` (whereis.rs),
//! as a directory listing: natively its own page, on the web the morgue proxy's list of names
//! (worker/gamedata-proxy.ts). Each row comes from the head of its file alone, the first two
//! kilobytes: the score line crawl prints there (hiscores.cc `hiscore_line`, verbose) says who,
//! how it ended and where. A morgue never changes, so what a head says is kept on this device.
//!
//! A game on this device leaves its morgue in its save directory instead (client::engine
//! `morgues`), whole and to hand.

use crate::front::Wake;
use crate::whereis::{morgue_dir_guesses, whereis_version};
use isorun_client::engine::{self, DeviceMorgue};
use isorun_client::platform::http;
use isorun_client::platform::storage::{load, save};
use isorun_client::servers::{self, Account, ServerInfo};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex};

/// One finished game, as its morgue's head tells it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MorgueSummary {
    /// `morgue-orbrun-20260915-155745.txt`
    pub file: String,
    /// when the game ended, as the file is named: `20260915-155745`
    pub stamp: String,
    pub score: Option<i64>,
    pub xl: Option<i64>,
    /// `VSEn`, as the lobby's Char column says it
    pub char: String,
    /// `Vine Stalker Enchanter`, as the morgue says it began
    pub began: String,
    pub title: String,
    /// `Trog`, or empty for none
    pub god: String,
    /// `Slain by a gnoll`: how it ended, without the damage
    pub end: String,
    /// `D:4`, as the lobby's Place column says it; empty for a game that left the dungeon
    pub place: String,
    pub turns: Option<i64>,
    /// the row it belongs to, as the home screen's game rows are named: `0.34`, `trunk`
    pub version: Option<String>,
    /// a wizard-mode or explore-mode game, which scores nothing
    pub wiz: bool,
}

/// how much of a morgue its head is: the score line and the overview's title, with room for a long death
pub const HEAD_BYTES: usize = 2048;

fn re(s: &str) -> Regex {
    Regex::new(s).unwrap()
}

static MORGUE_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"^morgue-.+-(\d{8}-\d{6})\.txt$"));

/// When the game a morgue's name stands for ended, `20260915-155745`; None for a name that is not a morgue's.
pub fn morgue_stamp(file: &str) -> Option<String> {
    MORGUE_FILE.captures(file).map(|c| c[1].to_string())
}

/// Species as the lobby abbreviates them (dat/species/*.yaml `short_name`): the ones with a name of
/// their own, and the old ones a morgue may still name. Every other species is its first two letters.
const SPECIES_ABBR: [(&str, &str); 23] = [
    ("Deep Elf", "DE"),
    ("High Elf", "HE"),
    ("Sludge Elf", "SE"),
    ("Hill Orc", "HO"),
    ("Lava Orc", "LO"),
    ("Deep Dwarf", "DD"),
    ("Mountain Dwarf", "MD"),
    ("Vine Stalker", "VS"),
    ("Gale Centaur", "GC"),
    ("Coglin", "Co"),
    ("Demigod", "Dg"),
    ("Demonspawn", "Ds"),
    ("Armataur", "At"),
    ("Mayflytaur", "My"),
    ("Meteoran", "Me"),
    ("Vampire", "Vp"),
    ("Djinni", "Dj"),
    ("Gargoyle", "Gr"),
    ("Merfolk", "Mf"),
    ("Octopode", "Op"),
    ("Poltergeist", "Po"),
    ("Revenant", "Re"),
    ("Draconian", "Dr"),
];

/// the colours a Draconian can be: every one is `Dr`
const DRACONIANS: [&str; 9] = ["Red", "White", "Green", "Yellow", "Grey", "Black", "Purple", "Mottled", "Pale"];

const OTHER_SPECIES: [&str; 18] = [
    "Barachi", "Centaur", "Felid", "Formicid", "Ghoul", "Gnoll", "Halfling", "Human", "Kenku", "Kobold", "Minotaur", "Mummy", "Naga", "Ogre", "Oni",
    "Spriggan", "Tengu", "Troll",
];

/// Backgrounds as the lobby abbreviates them (dat/jobs/*.yaml `short_name`, and the old ones); every other is its first two letters.
const JOB_ABBR: [(&str, &str); 18] = [
    ("Air Elementalist", "AE"),
    ("Earth Elementalist", "EE"),
    ("Fire Elementalist", "FE"),
    ("Ice Elementalist", "IE"),
    ("Chaos Knight", "CK"),
    ("Cinder Acolyte", "CA"),
    ("Hedge Wizard", "HW"),
    ("Abyssal Knight", "AK"),
    ("Death Knight", "DK"),
    ("Arcane Marksman", "AM"),
    ("Venom Mage", "VM"),
    ("Conjurer", "Cj"),
    ("Forgewright", "Fw"),
    ("Hexslinger", "Hs"),
    ("Wanderer", "Wn"),
    ("Warper", "Wr"),
    ("Wizard", "Wz"),
    ("Transmuter", "Tm"),
];

/// every species a morgue may begin with, longest first, so `Deep Elf` is not read as `Deep`
static SPECIES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let mut all: Vec<String> = SPECIES_ABBR.iter().map(|(s, _)| s.to_string()).collect();
    all.extend(DRACONIANS.iter().map(|c| format!("{c} Draconian")));
    all.extend(OTHER_SPECIES.iter().map(|s| s.to_string()));
    all.sort_by_key(|s| std::cmp::Reverse(s.len()));
    all
});

fn first_two(s: &str) -> String {
    s.chars().take(2).collect()
}

/// The lobby's Char for a species and background as a morgue words them (`Vine Stalker
/// Enchanter`): `VSEn`. The species is the longest name it starts with; one it does not know is
/// its first word.
pub fn char_of(began: &str) -> String {
    let species = SPECIES
        .iter()
        .find(|s| began == s.as_str() || began.starts_with(&format!("{s} ")))
        .cloned()
        .unwrap_or_else(|| began.split(' ').next().unwrap_or("").to_string());
    let job = began[species.len().min(began.len())..].trim();
    let sp = if species.ends_with(" Draconian") {
        "Dr".to_string()
    } else {
        SPECIES_ABBR.iter().find(|(s, _)| *s == species).map_or_else(|| first_two(&species), |(_, a)| a.to_string())
    };
    let jb = if job.is_empty() { String::new() } else { JOB_ABBR.iter().find(|(j, _)| *j == job).map_or_else(|| first_two(job), |(_, a)| a.to_string()) };
    sp + &jb
}

/// Branches by the name a morgue gives them (branch-data.h's long names), as the lobby's Place says them.
const BRANCH_ABBR: [(&str, &str); 41] = [
    ("the Dungeon", "D"),
    ("the Ecumenical Temple", "Temple"),
    ("the Orcish Mines", "Orc"),
    ("the Elven Halls", "Elf"),
    ("the Dwarven Hall", "Dwarf"),
    ("the Lair of Beasts", "Lair"),
    ("the Swamp", "Swamp"),
    ("the Shoals", "Shoals"),
    ("the Snake Pit", "Snake"),
    ("the Spider Nest", "Spider"),
    ("the Pits of Slime", "Slime"),
    ("the Vaults", "Vaults"),
    ("the Hall of Blades", "Blade"),
    ("the Crypt", "Crypt"),
    ("the Tomb of the Ancients", "Tomb"),
    ("the Depths", "Depths"),
    ("the Vestibule of Hell", "Hell"),
    ("the Iron City of Dis", "Dis"),
    ("Gehenna", "Geh"),
    ("Cocytus", "Coc"),
    ("Tartarus", "Tar"),
    ("the Realm of Zot", "Zot"),
    ("the Enchanted Forest", "Forest"),
    ("the Abyss", "Abyss"),
    ("Pandemonium", "Pan"),
    ("a ziggurat", "Zig"),
    ("a Labyrinth", "Lab"),
    ("a bazaar", "Bazaar"),
    ("a treasure trove", "Trove"),
    ("a sewer", "Sewer"),
    ("an ossuary", "Ossuary"),
    ("a bailey", "Bailey"),
    ("a Gauntlet", "Gauntlet"),
    ("an ice cave", "IceCv"),
    ("a volcano", "Volcano"),
    ("a wizard's laboratory", "WizLab"),
    ("the Desolation of Salt", "Desolation"),
    ("the Arena", "Arena"),
    ("the Crucible of Flesh", "Crucible"),
    ("the Necropolis", "Necropolis"),
    ("a gutter gulch", "Gulch"),
];

static PLACE_WORDS: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:on level (\d+) of|in) (.+)$"));
static ARTICLE: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:the|an?) "));

/// Where a game ended, as the lobby says it (`D:4`, `Temple`), from the way a morgue says it
/// (place.cc `prep_branch_level_name`): `on level 4 of the Dungeon`, `in the Ecumenical Temple`.
/// None when it is not a place.
pub fn place_of(words: &str) -> Option<String> {
    let c = PLACE_WORDS.captures(words)?;
    let name = &c[2];
    let the = format!("the {name}");
    let branch = BRANCH_ABBR.iter().find(|(n, _)| *n == name || *n == the).map_or_else(|| ARTICLE.replace(name, "").into_owned(), |(_, a)| a.to_string());
    Some(match c.get(1) {
        Some(depth) => format!("{branch}:{}", depth.as_str()),
        None => branch,
    })
}

/// the score line: `545 orbrun the Covert (level 7, 0/33 HPs)`, then `*WIZ*` or `*EXPLORE*` for a game that scores nothing
static SCORE_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^(\d+) (\S+)(?: (.+?))? \(level (\d+), -?\d+/\d+(?: \(\d+\))? HPs\)( \*(?:WIZ|EXPLORE)\*)?$"));
/// where the place stands in a line: at its end, after the death's own words or `...`, a vault's description and a date after it
static PLACE_AT: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|\.\.\. | )((?:on level \d+ of|in) .+?)(?: \([^)]*\))?(?: on [A-Z][a-z]+ \d+, \d{4})?\.$"));
static VERSION: LazyLock<Regex> = LazyLock::new(|| re(r"version (\S+)"));
static TURNS: LazyLock<Regex> = LazyLock::new(|| re(r"\((\d+) turns\)"));
static BEGAN: LazyLock<Regex> = LazyLock::new(|| re(r"^Began as an? (.+?) on [A-Z][a-z]+ \d+, \d{4}\.$"));
static GOD: LazyLock<Regex> = LazyLock::new(|| re(r"^Was (?:an? |the )?.*? of (.+?)(?: \(penitent\))?\.$"));
static XOM: LazyLock<Regex> = LazyLock::new(|| re(r"^Was an? (?:Favourite )?Plaything of Xom\.$"));
static DAMAGE: LazyLock<Regex> = LazyLock::new(|| re(r" \(\d+ damage\)$"));

/// What a morgue's head says of its game. A file that is not a morgue (an error page) says nothing but its name.
pub fn parse_morgue(file: &str, text: &str) -> MorgueSummary {
    let mut out = MorgueSummary { file: file.to_string(), stamp: morgue_stamp(file).unwrap_or_default(), ..Default::default() };
    let lines: Vec<&str> = text.split('\n').map(str::trim).collect();
    if let Some(v) = lines.first().and_then(|l| VERSION.captures(l)) {
        out.version = whereis_version(&v[1]);
    }
    let Some(at) = lines.iter().position(|l| SCORE_LINE.is_match(l)) else { return out };
    let s = SCORE_LINE.captures(lines[at]).unwrap();
    out.score = s[1].parse().ok();
    out.title = s.get(3).map_or("", |m| m.as_str()).to_string();
    out.xl = s[4].parse().ok();
    out.wiz = s.get(5).is_some();
    // the death's lines, up to the game's length or the blank line the score ends at
    let mut rest: Vec<String> = Vec::new();
    for l in &lines[at + 1..] {
        if l.is_empty() || l.starts_with("The game lasted") {
            if let Some(t) = TURNS.captures(l) {
                out.turns = t[1].parse().ok();
            }
            break;
        }
        if let Some(b) = BEGAN.captures(l) {
            out.began = b[1].to_string();
            out.char = char_of(&b[1]);
            continue;
        }
        if rest.is_empty() {
            if let Some(g) = GOD.captures(l) {
                out.god = g[1].to_string();
                continue;
            }
            if XOM.is_match(l) {
                out.god = "Xom".into();
                continue;
            }
        }
        rest.push(l.to_string());
    }
    // the place: the last line that ends with one, which for a quit is the death's own line ("Quit the
    // game on level 1 of the Dungeon on Sept 14, 2026.")
    for i in (0..rest.len()).rev() {
        let Some(p) = PLACE_AT.captures(&rest[i]) else { continue };
        let Some(place) = place_of(&p[1]) else { continue };
        out.place = place;
        if i == 0 {
            let cut = p.get(0).unwrap().start();
            rest[0] = rest[0][..cut].trim().to_string();
        }
        break;
    }
    let end = rest.first().map_or("", String::as_str);
    out.end = DAMAGE.replace(end, "").trim_end_matches('.').to_string();
    out
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Sep 15 (in `this_year`), Sep 15, 2025 (another)
pub fn morgue_date(stamp: &str, this_year: i64) -> String {
    let digits = |r: std::ops::Range<usize>| stamp.get(r).filter(|d| d.bytes().all(|b| b.is_ascii_digit())).and_then(|d| d.parse::<i64>().ok());
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(4..6), digits(6..8)) else { return String::new() };
    let name = MONTHS.get((month - 1).max(0) as usize).copied().unwrap_or("");
    if year == this_year {
        format!("{name} {day}")
    } else {
        format!("{name} {day}, {year}")
    }
}

/// The year it is now, in UTC.
pub fn this_year() -> i64 {
    let days = (isorun_client::platform::now_ms() / 86_400_000.0).floor() as i64;
    // days since 1970-01-01 to a civil year (Howard Hinnant's `civil_from_days`)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    yoe + era * 400 + i64::from(mp >= 10)
}

// ------------------------------------------------------------------ on a server

/// A morgue's name in a listing page: nginx's autoindex, Apache's and fancyindex's alike link
/// each file by its name (or its path).
static LISTED_MORGUE: LazyLock<Regex> = LazyLock::new(|| re(r#"href="(?:[^"]*/)?(morgue-[^"/?#]+-\d{8}-\d{6}\.txt)""#));
static INDEX_TITLE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)<title>\s*Index of "));

/// The morgues a directory lists, newest first: from the server's own listing page (natively),
/// or from the proxy's names one to a line (on the web). None when the answer is no listing (a
/// server that answers every address with its home page).
pub fn listed_morgues(body: &str) -> Option<Vec<String>> {
    let mut files: Vec<String> = if body.contains("href=") || INDEX_TITLE.is_match(body) {
        if !LISTED_MORGUE.is_match(body) && !INDEX_TITLE.is_match(body) {
            return None;
        }
        LISTED_MORGUE.captures_iter(body).map(|c| percent_decode(&c[1])).collect()
    } else {
        let names: Vec<String> = body.lines().map(str::trim).filter(|l| morgue_stamp(l).is_some()).map(String::from).collect();
        if names.is_empty() && !body.trim().is_empty() {
            return None;
        }
        names
    };
    files.sort_by(|a, b| morgue_stamp(b).cmp(&morgue_stamp(a)));
    files.dedup();
    Some(files)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// The address of a file in a server's morgue directory, or of the directory itself (a path
/// ending `/`): the server's own natively, the page's proxy in a browser.
pub fn morgue_url(server: &ServerInfo, path: &str) -> Option<String> {
    let (scheme, rest) = server.http.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = &rest[..rest.find('/').unwrap_or(rest.len())];
    let path = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
    if cfg!(target_arch = "wasm32") {
        Some(format!("{}/morgue-proxy/{host}{path}", isorun_client::servers::web_origin()))
    } else {
        Some(format!("{scheme}://{host}{path}"))
    }
}

const HEADS_KEY: &str = "isorun.morgueHeads";
/// how many heads this device keeps: a morgue's head is a few hundred bytes, and the oldest kept go first
const HEADS_KEPT: usize = 1000;

#[derive(Default, Serialize, Deserialize)]
struct Heads {
    /// the heads by `<host><dir><file>`, and the order they were kept in
    heads: BTreeMap<String, MorgueSummary>,
    order: Vec<String>,
}

/// The key a server morgue's head is kept by.
pub fn head_key(server: &ServerInfo, dir: &str, file: &str) -> String {
    format!("{}{dir}{file}", server.host)
}

/// What a morgue's head said when it was read before.
pub fn kept_head(key: &str) -> Option<MorgueSummary> {
    load::<Heads>(HEADS_KEY, Heads::default()).heads.get(key).cloned()
}

/// Keep what a head said: a morgue never changes. Only a head that read as one is kept: a page in
/// its place (a server's error) is asked again another time.
pub fn keep_head(key: &str, head: &MorgueSummary) {
    if head.score.is_none() {
        return;
    }
    let mut all = load::<Heads>(HEADS_KEY, Heads::default());
    if all.heads.insert(key.to_string(), head.clone()).is_none() {
        all.order.push(key.to_string());
    }
    while all.order.len() > HEADS_KEPT {
        let gone = all.order.remove(0);
        all.heads.remove(&gone);
    }
    save(HEADS_KEY, &all);
}

// ------------------------------------------------------------------ an account's book of them

/// how many of an account's games Morgues lists: the newest
pub const MORGUES_SHOWN: usize = 300;
/// how many heads are read at once
const MORGUE_READERS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookState {
    /// looking for the morgue directory
    Listing,
    /// listed: the heads are being read
    Reading,
    Ready,
    /// no game finished yet
    Empty,
    /// the server lists no morgue directory for the account that this app can read
    Unlisted,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MorgueSort {
    /// the newest first
    Date,
    /// the best scores first: the high scores
    Score,
}

/// A game in an account's book: its file, its head once read, and on this device its whole text.
#[derive(Clone, Debug)]
pub struct MorgueGame {
    pub file: String,
    pub summary: Option<MorgueSummary>,
    pub text: Option<String>,
}

struct Listing {
    dirs: Vec<String>,
    at: usize,
    known: bool,
    request: http::Request,
}

type DeviceSlot = Arc<Mutex<Option<Vec<DeviceMorgue>>>>;

/// An account's Morgues as read so far: a server's directory is listed, then each morgue's head
/// read, a few at a time (each kept, so a second look reads none of them again); this device's
/// are read whole at once. Kept while a morgue of them is read, so Back finds the list as it was.
pub struct MorgueBook {
    pub account: Account,
    pub server: ServerInfo,
    pub state: BookState,
    /// the morgue directory on the server they are in
    pub dir: Option<String>,
    /// every game, newest first
    pub games: Vec<MorgueGame>,
    /// how many older ones there are than the newest MORGUES_SHOWN
    pub more: usize,
    pub sort: MorgueSort,
    listing: Option<Listing>,
    next: usize,
    heads: Vec<(usize, http::Request)>,
    device: Option<DeviceSlot>,
}

impl MorgueBook {
    pub fn open(account: Account, server: ServerInfo, wake: &Wake) -> Self {
        let mut book = MorgueBook {
            account,
            server,
            state: BookState::Listing,
            dir: None,
            games: Vec::new(),
            more: 0,
            sort: MorgueSort::Date,
            listing: None,
            next: 0,
            heads: Vec::new(),
            device: None,
        };
        if book.server.offline {
            let slot: DeviceSlot = Arc::new(Mutex::new(None));
            let put = slot.clone();
            let wake = wake.clone();
            engine::morgues(&book.account.username, move |found| {
                if let Ok(mut s) = put.lock() {
                    *s = Some(found);
                }
                wake();
            });
            book.device = Some(slot);
        } else {
            let known = servers::get_morgue_dir(&book.server.id, &book.account.username).filter(|d| !d.is_empty());
            let dirs = known.clone().map_or_else(|| morgue_dir_guesses(&book.account.username), |d| vec![d]);
            book.list(dirs, 0, known.is_some(), wake);
        }
        book
    }

    /// Ask the next directory for its listing, from `at` on; none left that lists is no list.
    fn list(&mut self, dirs: Vec<String>, mut at: usize, known: bool, wake: &Wake) {
        while at < dirs.len() {
            if let Some(url) = morgue_url(&self.server, &dirs[at]) {
                let wake = wake.clone();
                let request = http::get(&url, move || wake());
                self.listing = Some(Listing { dirs, at, known, request });
                return;
            }
            at += 1;
        }
        self.listing = None;
        self.state = BookState::Unlisted;
    }

    /// Whether something is still on its way.
    pub fn busy(&self) -> bool {
        self.listing.is_some() || !self.heads.is_empty() || self.device.is_some()
    }

    /// Take what has come; true when the book changed.
    pub fn poll(&mut self, wake: &Wake) -> bool {
        let mut changed = false;
        if let Some(slot) = &self.device {
            let found = slot.lock().ok().and_then(|mut s| s.take());
            if let Some(found) = found {
                self.device = None;
                let mut games: Vec<MorgueGame> =
                    found.into_iter().map(|m| MorgueGame { summary: Some(parse_morgue(&m.file, &m.text)), file: m.file, text: Some(m.text) }).collect();
                games.sort_by(|a, b| morgue_stamp(&b.file).cmp(&morgue_stamp(&a.file)));
                self.state = if games.is_empty() { BookState::Empty } else { BookState::Ready };
                self.games = games;
                changed = true;
            }
        }
        if let Some(listing) = &self.listing {
            if let Some(body) = listing.request.take() {
                let Listing { dirs, at, known, .. } = self.listing.take().unwrap();
                changed = true;
                match body.map(|b| listed_morgues(&String::from_utf8_lossy(&b))) {
                    Ok(Some(files)) => {
                        if !known {
                            servers::set_morgue_dir(&self.server.id, &self.account.username, &dirs[at]);
                        }
                        self.dir = Some(dirs[at].clone());
                        self.more = files.len().saturating_sub(MORGUES_SHOWN);
                        self.games = files.into_iter().take(MORGUES_SHOWN).map(|file| MorgueGame { file, summary: None, text: None }).collect();
                        self.state = if self.games.is_empty() { BookState::Empty } else { BookState::Reading };
                    }
                    Ok(None) => self.list(dirs, at + 1, known, wake),
                    // a status the server answered with is no listing in this directory; no network is no answer at all
                    Err(e) if e.contains("status") || e.contains("HTTP ") => self.list(dirs, at + 1, known, wake),
                    Err(_) => self.state = BookState::Failed,
                }
            }
        }
        let mut still = Vec::new();
        for (i, request) in std::mem::take(&mut self.heads) {
            match request.take() {
                None => still.push((i, request)),
                Some(body) => {
                    let g = &mut self.games[i];
                    // a file that would not read is still a game: its row says when, and opens it to try again
                    let head = parse_morgue(&g.file, &body.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default());
                    if let Some(dir) = &self.dir {
                        keep_head(&head_key(&self.server, dir, &g.file), &head);
                    }
                    g.summary = Some(head);
                    changed = true;
                }
            }
        }
        self.heads = still;
        if self.state == BookState::Reading {
            changed |= self.read_heads(wake);
        }
        changed
    }

    /// Start reading heads up to MORGUE_READERS at once; the ones kept on this device need no reading.
    fn read_heads(&mut self, wake: &Wake) -> bool {
        let Some(dir) = self.dir.clone() else { return false };
        let mut changed = false;
        while self.heads.len() < MORGUE_READERS && self.next < self.games.len() {
            let i = self.next;
            self.next += 1;
            let file = self.games[i].file.clone();
            if let Some(kept) = kept_head(&head_key(&self.server, &dir, &file)) {
                self.games[i].summary = Some(kept);
                changed = true;
                continue;
            }
            match morgue_url(&self.server, &format!("{dir}{file}")) {
                Some(url) => {
                    let wake = wake.clone();
                    self.heads.push((i, http::get_head(&url, Some(HEAD_BYTES), move || wake())));
                }
                None => self.games[i].summary = Some(parse_morgue(&file, "")),
            }
        }
        if self.heads.is_empty() && self.next >= self.games.len() {
            self.state = BookState::Ready;
            changed = true;
        }
        changed
    }

    /// The games in the order on show: the newest first, or the best scores first.
    pub fn sorted(&self) -> Vec<&MorgueGame> {
        let mut all: Vec<&MorgueGame> = self.games.iter().collect();
        if self.sort == MorgueSort::Score {
            all.sort_by_key(|g| std::cmp::Reverse(g.summary.as_ref().and_then(|s| s.score).unwrap_or(-1)));
        }
        all
    }

    /// A game by when it ended.
    pub fn game(&self, stamp: &str) -> Option<&MorgueGame> {
        self.games.iter().find(|g| morgue_stamp(&g.file).as_deref() == Some(stamp))
    }

    /// The address of a game's morgue on its server.
    pub fn url_of(&self, game: &MorgueGame) -> Option<String> {
        morgue_url(&self.server, &format!("{}{}", self.dir.as_deref()?, game.file))
    }

    /// The address of a game's morgue to open in a browser: the server's own, never the proxy.
    pub fn href_of(&self, game: &MorgueGame) -> Option<String> {
        Some(format!("{}{}{}", self.server.http.trim_end_matches('/'), self.dir.as_deref()?, game.file))
    }
}

/// A game in Morgues, said in full: the score, the character, how and where it ended, and when.
pub fn morgue_here(m: Option<&MorgueSummary>, stamp: &str, this_year: i64) -> String {
    let when = morgue_date(stamp, this_year);
    let Some(m) = m.filter(|m| m.score.is_some()) else {
        return if m.is_some() { format!("A game that ended {when}; its morgue would not read.") } else { format!("A game that ended {when}.") };
    };
    let mut who = [m.title.as_str(), m.began.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    if let Some(xl) = m.xl {
        who.push_str(&format!(", XL{xl}"));
    }
    if !m.god.is_empty() {
        who.push_str(&format!(", of {}", m.god));
    }
    let wiz = if m.wiz { " (wizard mode)" } else { "" };
    let place = if m.place.is_empty() { String::new() } else { format!(" on {}", m.place) };
    let turns = m.turns.filter(|t| *t > 0).map(|t| format!(", turn {t}")).unwrap_or_default();
    format!("{} points{wiz}: {who}. {}{place}, {when}{turns}.", m.score.unwrap_or(0), m.end)
}

/// A game's row in Morgues, the lobby's columns in a line: `545 · VSEn XL7 · D:4`.
pub fn morgue_line(m: Option<&MorgueSummary>, stamp: &str, this_year: i64) -> String {
    match m.filter(|m| m.score.is_some()) {
        Some(m) => {
            let char = [m.char.clone(), m.xl.map(|x| format!("XL{x}")).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            [m.score.unwrap_or(0).to_string(), char, m.place.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
        }
        None => morgue_date(stamp, this_year),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A morgue's head, as crawl writes it (hiscores.cc `hiscore_line`, verbose), and the overview's title under it.
    fn head(version: &str, lines: &[String]) -> String {
        let mut all =
            vec![format!(" Dungeon Crawl Stone Soup version {version} (webtiles) character file."), String::new(), "Game seed: 27".into(), String::new()];
        all.extend(lines.iter().cloned());
        all.extend([String::new(), "orbrun the Covert (Vine Stalker Enchanter)          Turns: 2296, Time: 00:20:19".into(), String::new()]);
        all.join("\n")
    }

    fn at(l: &str) -> String {
        format!("             {l}")
    }

    fn slain() -> String {
        head(
            "0.35-a0-1027-gfe65402f27",
            &[
                "545 orbrun the Covert (level 7, 0/33 HPs)".into(),
                at("Began as a Vine Stalker Enchanter on Sept 15, 2026."),
                at("Slain by a gnoll"),
                at("... wielding a +0 halberd of entangling"),
                at(" (1 damage)"),
                at("... on level 4 of the Dungeon."),
                at("The game lasted 00:20:18 (2296 turns)."),
            ],
        )
    }

    #[test]
    fn reads_a_death_without_its_damage_and_the_place_on_a_line_of_its_own() {
        assert_eq!(
            parse_morgue("morgue-orbrun-20260915-155745.txt", &slain()),
            MorgueSummary {
                file: "morgue-orbrun-20260915-155745.txt".into(),
                stamp: "20260915-155745".into(),
                score: Some(545),
                xl: Some(7),
                char: "VSEn".into(),
                began: "Vine Stalker Enchanter".into(),
                title: "the Covert".into(),
                god: String::new(),
                end: "Slain by a gnoll".into(),
                place: "D:4".into(),
                turns: Some(2296),
                version: Some("trunk".into()),
                wiz: false,
            }
        );
        let next_day = head(
            "0.35-a0-1027-gfe65402f27",
            &[
                "53 orbrun the Sneak (level 3, -4/16 HPs)".into(),
                at("Began as a Vine Stalker Enchanter on Sept 15, 2026."),
                at("Slain by Natasha (6 damage)"),
                at("... on level 2 of the Dungeon on Sept 16, 2026."),
                at("The game lasted 00:07:16 (1202 turns)."),
            ],
        );
        let later = parse_morgue("morgue-orbrun-20260916-000707.txt", &next_day);
        assert_eq!((later.end.as_str(), later.place.as_str()), ("Slain by Natasha", "D:2"));
        let smited = head(
            "0.35-a0-1027-gfe65402f27",
            &[
                "56 orbrun the Trooper (level 3, -9/34 HPs)".into(),
                at("Began as a Minotaur Fighter on Sept 14, 2026."),
                at("Killed by divine providence"),
                at("... invoked by an orc priest"),
                at(" (12 damage)"),
                at("... on level 2 of the Dungeon on Sept 15, 2026."),
                at("The game lasted 00:12:20 (960 turns)."),
            ],
        );
        assert_eq!(parse_morgue("x", &smited).end, "Killed by divine providence");
    }

    #[test]
    fn reads_a_quit_whose_place_is_on_its_own_line() {
        let quit = head(
            "0.34.1-4-g0e95e087e2",
            &[
                "0 orbrun the Cudgeller (level 1, 20/20 HPs)".into(),
                at("Began as a Gnoll Reaver on Sept 10, 2026."),
                at("Quit the game on level 1 of the Dungeon on Sept 14, 2026."),
                at("The game lasted 00:00:34 (30 turns)."),
            ],
        );
        let q = parse_morgue("morgue-orbrun-20260914-190808.txt", &quit);
        assert_eq!((q.score, q.end.as_str(), q.place.as_str(), q.char.as_str(), q.version.as_deref()), (Some(0), "Quit the game", "D:1", "GnRe", Some("0.34")));
    }

    #[test]
    fn reads_a_god_a_win_a_wizard_and_places_off_the_main_dungeon() {
        let head = |lines: &[&str]| {
            let mut all = vec![" Dungeon Crawl Stone Soup version 0.34.1 (webtiles) character file.", ""];
            all.extend(lines);
            all.push("");
            parse_morgue("morgue-kai-20261001-101010.txt", &all.join("\n"))
        };
        let won = head(&[
            "1845630 kai the Conqueror (level 27, 250/250 HPs)",
            "             Began as a Deep Elf Air Elementalist on Sept 1, 2026.",
            "             Was the Champion of Vehumet.",
            "             Escaped with the Orb",
            "             ... and 15 runes on Sept 9, 2026!",
            "             The game lasted 10:01:02 (98765 turns).",
        ]);
        assert_eq!(
            (won.score, won.char.as_str(), won.god.as_str(), won.end.as_str(), won.place.as_str()),
            (Some(1845630), "DEAE", "Vehumet", "Escaped with the Orb", "")
        );
        let abyss = head(&[
            "12 kai the Stick-Twirler (level 2, -1/20 HPs) *WIZ*",
            "             Began as a Red Draconian Monk on Sept 1, 2026.",
            "             Was a Plaything of Xom.",
            "             Slain by a jackal",
            "             ... on level 3 of the Abyss.",
            "             The game lasted 00:01:02 (98 turns).",
        ]);
        assert_eq!((abyss.char.as_str(), abyss.god.as_str(), abyss.place.as_str(), abyss.wiz), ("DrMo", "Xom", "Abyss:3", true));
        let temple = head(&[
            "3 kai the Mendicant (level 1, 0/12 HPs)",
            "             Began as a Human Wanderer on Sept 1, 2026.",
            "             Was a Follower of Trog.",
            "             Slain by a kobold",
            "             ... in the Ecumenical Temple (a temple of all gods).",
            "             The game lasted 00:01:02 (98 turns).",
        ]);
        assert_eq!((temple.char.as_str(), temple.god.as_str(), temple.place.as_str()), ("HuWn", "Trog", "Temple"));
    }

    #[test]
    fn says_nothing_but_its_name_for_a_file_that_is_not_a_morgue() {
        let m = parse_morgue("morgue-orbrun-20260915-155745.txt", "<html><body>502 Bad Gateway</body></html>");
        assert_eq!((m.stamp.as_str(), m.score, m.char.as_str(), m.end.as_str()), ("20260915-155745", None, "", ""));
    }

    #[test]
    fn abbreviates_a_species_and_background_as_the_lobby_does() {
        for (began, char) in [
            ("Vine Stalker Enchanter", "VSEn"),
            ("Minotaur Fighter", "MiFi"),
            ("Mountain Dwarf Hedge Wizard", "MDHW"),
            ("Deep Elf Conjurer", "DECj"),
            ("Grey Draconian Forgewright", "DrFw"),
            ("Gnoll Reaver", "GnRe"),
            ("Demigod Air Elementalist", "DgAE"),
            ("Coglin Gladiator", "CoGl"),
        ] {
            assert_eq!(char_of(began), char);
        }
    }

    #[test]
    fn names_a_place_as_the_place_column_does() {
        for (words, place) in [
            ("on level 4 of the Dungeon", "D:4"),
            ("on level 2 of the Lair of Beasts", "Lair:2"),
            ("on level 5 of the Realm of Zot", "Zot:5"),
            ("in the Vestibule of Hell", "Hell"),
            ("in Pandemonium", "Pan"),
            ("on level 3 of Gehenna", "Geh:3"),
            ("in a bazaar", "Bazaar"),
        ] {
            assert_eq!(place_of(words).as_deref(), Some(place));
        }
        assert_eq!(place_of("Slain by a rat"), None);
    }

    #[test]
    fn says_the_day_and_the_year_when_it_is_not_this_one() {
        assert_eq!(morgue_date("20260915-155745", 2026), "Sep 15");
        assert_eq!(morgue_date("20251231-235959", 2026), "Dec 31, 2025");
        assert!(this_year() >= 2026);
    }

    #[test]
    fn lists_a_directory_from_a_listing_page_or_the_proxys_names_newest_first() {
        let page = r#"<html><head><title>Index of /crawl/morgue/kai/</title></head><body><a href="../">../</a>
<a href="morgue-kai-20260914-190808.txt">morgue-kai-20260914-190808.txt</a>
<a href="kai.where">kai.where</a>
<a href="/crawl/morgue/kai/morgue-kai-20260920-193823.txt">x</a></body></html>"#;
        assert_eq!(listed_morgues(page), Some(vec!["morgue-kai-20260920-193823.txt".into(), "morgue-kai-20260914-190808.txt".into()]));
        let names = "morgue-kai-20260914-190808.txt\nmorgue-kai-20260920-193823.txt\n";
        assert_eq!(listed_morgues(names).map(|f| f[0].clone()), Some("morgue-kai-20260920-193823.txt".into()));
        assert_eq!(listed_morgues("<html><body>Welcome to the server</body></html>"), None);
        assert_eq!(listed_morgues(""), Some(vec![]));
        assert_eq!(
            listed_morgues(r#"<title>Index of /m/</title><a href="morgue-a%20b-20260914-190808.txt">"#),
            Some(vec!["morgue-a b-20260914-190808.txt".into()])
        );
    }
}
