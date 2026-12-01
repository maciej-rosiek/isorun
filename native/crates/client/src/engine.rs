//! The offline engine: crawl on this device, with no server (the port of `packages/offline`
//! `server.ts`). The [`OfflineServer`] is the lobby and the relay a server's `ws_handler.py` and
//! `process_handler.py` are, a [`Transport`] like a server's socket; how crawl runs is the
//! platform's:
//!
//! - Linux, Android, macOS: a child process on crawl's own WebTiles socket, a Unix datagram socket
//!   (`unix`).
//! - Windows: a child process on its stdin and stdout, which
//!   `engine/patches/13-windows-webtiles.patch` gives crawl there.
//! - The web: the WebAssembly crawl of `engine/dist` in a Web Worker, run by
//!   `native/web/engine/worker.ts` through the page's `isorunEngine` module (`native/web`;
//!   `web`).
//!
//! An engine natively is a folder (`engine.json`, the `crawl` binary, its `dat`, `docs` and
//! `settings`, and the client's `gamedata/<version>/`, as `engine/native.sh` stages it):
//! `ISORUN_ENGINE_DIR`, `engine/` beside the executable, on Android `engine/` in the app's files
//! (unpacked from the APK's assets, the binary in the native library folder), or in a checkout
//! the native build in `engine/.work/stable`. The desktop (Linux, Windows) also downloads stable
//! and trunk into its data folder when the player asks (`native/store.rs`).

use crate::platform::net::{ConnEvent, Transport};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

type Wake = Arc<dyn Fn() + Send + Sync>;

/// The option defaults of a server build (initfile.cc `USING_DGL`) that a player notices: travel
/// and rest arrive at their end in one update, and a travel leaves its trail.
const SERVER_DEFAULTS: [&str; 3] = ["travel_delay=-1", "rest_delay=-1", "show_travel_trail=true"];

/// A token names its profile and lasts ten years: the account is only ever this device's.
const TOKEN_PREFIX: &str = "offline:";
const TOKEN_DAYS: i64 = 3650;

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const SAVE_NOTE_KEY: &str = "isorun.offline.save:";
const RC_KEY: &str = "isorun.offline.rc:";

/// A profile's name from what the login form was given: what crawl accepts in a name, no longer
/// than a server lets an account be. It names the profile's save folder too.
pub fn profile_name(name: &str) -> Option<String> {
    let n: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(20).collect();
    (!n.is_empty()).then_some(n)
}

/// A character the way a server's lobby names a save: "Kai, a level 3 Minotaur Berserker of Trog".
pub fn save_desc(f: &Value) -> Option<String> {
    let s = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if s("name").is_empty() || s("xl").is_empty() || s("race").is_empty() {
        return None;
    }
    let kind = [s("race"), s("cls")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    let god = s("god");
    Some(format!("{}, a level {} {kind}{}", s("name"), s("xl"), if god.is_empty() { String::new() } else { format!(" of {god}") }))
}

fn escape_html(s: &str) -> String {
    s.chars().map(|c| if "&<>\"'".contains(c) { format!("&#{};", c as u32) } else { c.to_string() }).collect()
}

/// A stored text: JSON text, as this app keeps values, or the raw text the web build's
/// `localStorage` holds for the same key (`rc.ts`, `saves.ts`), so both builds read each other's.
fn stored_text(raw: String) -> String {
    serde_json::from_str::<String>(&raw).unwrap_or(raw)
}

/// The profile's rc file, one for every game (`rc.ts`).
pub fn read_rc(profile: &str) -> String {
    crate::platform::storage::get_raw(&format!("{RC_KEY}{}", profile.to_lowercase())).map(stored_text).unwrap_or_default()
}

pub fn write_rc(profile: &str, contents: &str) {
    let key = format!("{RC_KEY}{}", profile.to_lowercase());
    if contents.is_empty() {
        crate::platform::storage::set_raw(&key, None);
    } else if cfg!(target_arch = "wasm32") {
        // raw, as the web build keeps it on the same origin
        crate::platform::storage::set_raw(&key, Some(contents));
    } else {
        crate::platform::storage::set_raw(&key, Some(&serde_json::to_string(contents).unwrap_or_default()));
    }
}

/// One engine build, as the lobby offers it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Build {
    /// `stable` or `trunk` ([`CHANNELS`]).
    pub channel: String,
    /// The gamedata version `game_client` announces: the crawl commit.
    pub version: String,
    /// crawl's own version string, `0.34.1-4-g0e95e087e2`.
    pub crawl_version: String,
}

impl Build {
    /// The release, `0.34`, or `trunk` (channels.ts `slotOf`).
    pub fn slot(&self) -> String {
        let v = &self.crawl_version;
        let mut parts = v.split(|c: char| !c.is_ascii_digit());
        match (parts.next(), parts.next()) {
            (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() && !v.contains("-a0") => format!("{a}.{b}"),
            _ => "trunk".into(),
        }
    }
    pub fn game_id(&self) -> String {
        format!("offline-{}", self.slot())
    }
    pub fn label(&self) -> String {
        let s = self.slot();
        if s == "trunk" {
            "DCSS trunk".into()
        } else {
            format!("DCSS {s}")
        }
    }
}

/// What crawl sent: a piece of its output (newline-ended JSON lines, cut anywhere: crawl sends
/// its socket's datagrams 2048 bytes at a time, through a UTF-8 character as readily as between
/// two), or a failure of the channel.
enum Output {
    Bytes(Vec<u8>),
    Error(String),
}

/// How a running crawl is asked to stop with its game saved.
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
enum Hangup {
    /// It saves and exits on its own, as on a server's SIGHUP.
    Exits,
    /// It saves where it stands and says so with a `*checkpoint` line, and is then terminated (the
    /// web build, which never exits on its own: OfflineServer.stop in server.ts).
    Checkpoint,
}

/// A running crawl, however it runs.
trait Process {
    /// A control message, as a server sends it down the socket.
    fn control(&mut self, json: &str);
    /// Typed text, as a server writes it to the terminal.
    fn keys(&mut self, text: &str) {
        self.control(&json!({ "msg": "text_input", "text": text }).to_string());
    }
    fn poll(&mut self, out: &mut Vec<Output>);
    /// Its exit code, once it has exited.
    fn exited(&mut self) -> Option<i32>;
    fn hangup(&mut self) -> Hangup;
    fn kill(&mut self);
    /// Wait (natively) up to `seconds` for it to exit after a hangup: the app saves on its way
    /// out. The web cannot wait; its worker is retired in the background (`retire`).
    fn wait_exit(&mut self, _seconds: f64) {}
    /// The connection is going and the process with it: on the web a stop's save still finishes.
    fn retire(&mut self) {
        self.kill();
    }
    /// The game is put away after a hangup: wait up to `seconds` for its save, then retire it.
    fn finish(mut self: Box<Self>, seconds: f64) {
        self.wait_exit(seconds);
        self.retire();
    }
    /// What it left behind when it stopped badly: how it stopped (a signal), what it wrote to its
    /// error output and crawl's own crash file. None when there is nothing to tell.
    fn crash_report(&mut self) -> Option<String> {
        None
    }
}

/// The line of a crash report the dialog shows: the first that says something. crawl's crash
/// file and its error output open with the error itself ("ASSERT(...) in 'x.cc' at line N
/// failed", "Cannot find ..."), or with the signal line this side writes.
fn crash_headline(report: &str) -> Option<String> {
    let line = report.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("---") && !l.starts_with("==="))?;
    let mut cut: String = line.chars().take(160).collect();
    if cut.len() < line.len() {
        cut.push('\u{2026}');
    }
    Some(cut)
}

/// How long a stop waits for crawl to save after its hangup before it is killed.
const STOP_SAVE: f64 = 5.0;

struct Game {
    process: Box<dyn Process>,
    /// The key its save's words are kept under (`saves.ts`).
    save_dir: String,
    /// The morgue crawl wrote as the game ended (end.cc `send_dump_info`): its path less `.txt`, as
    /// a server's `dump` is its URL less `.txt`; read back with [`read_dump`].
    dump: Option<String>,
    /// Crawl's output after its last newline: a line still coming, as bytes (see [`Output`]).
    partial: Vec<u8>,
    queueing: bool,
    pending: Vec<Value>,
    exit_reason: Option<(String, Option<String>)>,
    stopping: Option<(f64, Hangup)>,
    /// The messages crawl sent before the client was told its gamedata (the web fetches it first).
    held: Option<Vec<Value>>,
    /// Whether crawl has drawn a map yet (logged once: the log tells how far a game got).
    mapped: bool,
}

/// The lobby and the relay around crawl (server.ts `OfflineServer`).
pub struct OfflineServer {
    wake: Wake,
    greeted: bool,
    /// What goes to the client; filled from callbacks too (the web's save info).
    out: Arc<Mutex<Vec<ConnEvent>>>,
    user: String,
    logged_in: bool,
    game: Option<Game>,
    closed: bool,
}

impl OfflineServer {
    pub fn new(wake: Wake) -> Self {
        OfflineServer { wake, greeted: false, out: Arc::default(), user: crate::servers::DEFAULT_PROFILE.into(), logged_in: false, game: None, closed: false }
    }

    fn push(&self, e: ConnEvent) {
        if let Ok(mut o) = self.out.lock() {
            o.push(e);
        }
    }

    fn emit(&mut self, m: Value) {
        match self.game.as_mut().and_then(|g| g.held.as_mut()) {
            Some(held) if is_game_output(&m) => held.push(m),
            _ => self.push(ConnEvent::Message(m)),
        }
    }

    fn diag(&mut self, text: String) {
        self.push(ConnEvent::Diagnostic(text));
    }

    /// The lobby's "Play now" line (game_links.html): a link for each build this device plays,
    /// on the save in brackets after its name when the profile has one waiting. Sent once every
    /// build's save is known.
    fn send_game_links(&mut self) {
        let builds = host::builds();
        if builds.is_empty() {
            return;
        }
        let spans: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(vec![None; builds.len()]));
        for (i, b) in builds.iter().enumerate() {
            let href = format!("#play-{}", b.game_id());
            let (out, wake, spans) = (self.out.clone(), self.wake.clone(), spans.clone());
            let label = b.label();
            host::save_info(
                b,
                &self.user,
                Box::new(move |save: Option<String>| {
                    let span = match save {
                        Some(save) => format!("<span>{} <span><a href=\"{href}\">[{}]</a></span></span>", escape_html(&label), escape_html(&save)),
                        None => format!("<span><a href=\"{href}\">{}</a></span>", escape_html(&label)),
                    };
                    let Ok(mut spans) = spans.lock() else { return };
                    spans[i] = Some(span);
                    if spans.iter().all(Option::is_some) {
                        let content: String = spans.iter().flatten().cloned().collect();
                        if let Ok(mut o) = out.lock() {
                            o.push(ConnEvent::Message(json!({ "msg": "set_game_links", "content": content })));
                        }
                        wake();
                    }
                }),
            );
        }
    }

    fn receive(&mut self, msg: Value) {
        let kind = msg.get("msg").and_then(Value::as_str).unwrap_or("").to_string();
        match kind.as_str() {
            "login" | "token_login" => {
                let name = if kind == "login" {
                    msg.get("username").and_then(Value::as_str).map(str::to_string)
                } else {
                    msg.get("cookie").and_then(Value::as_str).and_then(|c| c.strip_prefix(TOKEN_PREFIX)).map(str::to_string)
                };
                if let Some(n) = name.as_deref().and_then(profile_name) {
                    self.user = n;
                }
                self.logged_in = true;
                let user = self.user.clone();
                self.emit(json!({ "msg": "login_success", "username": user }));
                self.send_game_links();
                return;
            }
            "set_login_cookie" => {
                let cookie = format!("{TOKEN_PREFIX}{}", self.user);
                self.emit(json!({ "msg": "login_cookie", "cookie": cookie, "expires": TOKEN_DAYS }));
                return;
            }
            "register" => {
                self.emit(json!({ "msg": "register_fail", "reason": "Offline play needs no account." }));
                return;
            }
            "get_rc" => {
                let contents = read_rc(&self.user);
                self.emit(json!({ "msg": "rcfile_contents", "game_id": msg.get("game_id").cloned().unwrap_or(Value::Null), "contents": contents }));
                return;
            }
            "set_rc" => {
                if let Some(c) = msg.get("contents").and_then(Value::as_str) {
                    write_rc(&self.user, c);
                }
                return;
            }
            "play" => {
                let id = msg.get("game_id").and_then(Value::as_str).unwrap_or("").to_string();
                self.play(&id);
                return;
            }
            "go_lobby" => {
                if self.game.is_some() {
                    self.stop();
                } else {
                    self.emit(json!({ "msg": "go_lobby" }));
                }
                return;
            }
            "pong" | "watch" | "chat_msg" | "forget_login_cookie" | "force_terminate" => return,
            _ => {}
        }
        let Some(g) = &mut self.game else { return };
        // process_handler.py handle_input: `input` goes to the terminal, which here is the
        // socket's text_input; every other message goes down the socket as it is
        if kind == "input" {
            let mut text: String =
                msg.get("data").and_then(Value::as_array).map(|a| a.iter().filter_map(|b| b.as_u64()).map(|b| b as u8 as char).collect()).unwrap_or_default();
            text.push_str(msg.get("text").and_then(Value::as_str).unwrap_or(""));
            if !text.is_empty() {
                g.process.keys(&text);
            }
        } else {
            g.process.control(&msg.to_string());
        }
    }

    fn play(&mut self, id: &str) {
        if self.game.is_some() {
            return;
        }
        let Some(b) = host::builds().into_iter().find(|b| b.game_id() == id) else {
            self.emit(json!({ "msg": "game_ended", "reason": "error", "message": format!("No offline game \"{id}\".") }));
            self.emit(json!({ "msg": "go_lobby" }));
            return;
        };
        // read before the rc file, so the player's own options win
        let mut extra: Vec<String> = Vec::new();
        for opt in SERVER_DEFAULTS {
            extra.push("-extra-opt-first".into());
            extra.push(opt.into());
        }
        let rc = read_rc(&self.user);
        match host::launch(&b, &self.user, extra, &rc, self.wake.clone()) {
            Ok((mut process, save_dir)) => {
                log::info!("the offline game started ({}), saves in {save_dir}", b.label());
                // the socket connection a server makes to the new process (connection.py)
                process.control(&json!({ "msg": "attach", "primary": true }).to_string());
                // A server sends game_client when crawl names its client_path, which only an
                // installed build does. The build's gamedata is known before the engine starts, so
                // it goes out now (natively) or once it is fetched (the web), and the client loads
                // it while the engine boots.
                let ready = host::gamedata_ready(&b.version, self.wake.clone());
                self.game = Some(Game {
                    process,
                    save_dir,
                    dump: None,
                    partial: Vec::new(),
                    queueing: false,
                    pending: Vec::new(),
                    exit_reason: None,
                    stopping: None,
                    held: None,
                    mapped: false,
                });
                self.emit(json!({ "msg": "game_started" }));
                if ready {
                    self.emit(json!({ "msg": "game_client", "version": b.version, "content": "" }));
                } else if let Some(g) = &mut self.game {
                    g.held = Some(Vec::new());
                }
            }
            Err(e) => {
                log::error!("the offline engine did not start: {e}");
                self.emit(json!({ "msg": "game_ended", "reason": "error", "message": format!("The engine did not start: {e}") }));
                self.emit(json!({ "msg": "go_lobby" }));
            }
        }
    }

    /// End the game with its state saved, as a server's SIGHUP does.
    fn stop(&mut self) {
        let Some(g) = &mut self.game else { return };
        if g.stopping.is_none() {
            let how = g.process.hangup();
            g.stopping = Some((crate::platform::seconds(), how));
        }
    }

    fn pump(&mut self) {
        // the web's gamedata, fetched while crawl boots
        if let Some(g) = &mut self.game {
            if g.held.is_some() {
                match host::gamedata_status() {
                    Some(Ok(version)) => {
                        let held = g.held.take().unwrap_or_default();
                        self.push(ConnEvent::Message(json!({ "msg": "game_client", "version": version, "content": "" })));
                        for m in held {
                            self.push(ConnEvent::Message(m));
                        }
                    }
                    Some(Err(e)) => {
                        g.held = None;
                        g.exit_reason = Some(("error".into(), Some(format!("The game's files did not load: {e}"))));
                        g.process.kill();
                        self.ended(-1);
                        return;
                    }
                    None => {}
                }
            }
        }
        let Some(g) = &mut self.game else { return };
        let started = crate::platform::seconds();
        let mut chunks = Vec::new();
        g.process.poll(&mut chunks);
        let mut lines = Vec::new();
        let mut errors = Vec::new();
        let mut bytes = 0;
        for o in chunks {
            match o {
                Output::Bytes(b) => {
                    bytes += b.len();
                    split_lines(&mut g.partial, &b, &mut lines);
                }
                Output::Error(e) => errors.push(e),
            }
        }
        let split = crate::platform::seconds();
        for e in errors {
            self.diag(e);
        }
        let count = lines.len();
        let mut slowest = (0.0, 0usize, String::new());
        for line in lines {
            let t = crate::platform::seconds();
            self.line(&line);
            let took = crate::platform::seconds() - t;
            if took > slowest.0 {
                slowest = (took, line.len(), line.chars().take(40).collect());
            }
            if self.game.is_none() {
                return;
            }
        }
        // the next report's clue: what of crawl's output held the frame
        let total = crate::platform::seconds() - started;
        if total >= 0.25 {
            log::warn!(
                "slow frame: crawl's output took {:.0} ms ({bytes} bytes in {:.0} ms, {count} lines, the slowest {} bytes in {:.0} ms: {})",
                total * 1000.0,
                (split - started) * 1000.0,
                slowest.1,
                slowest.0 * 1000.0,
                slowest.2
            );
        }
        let Some(g) = &mut self.game else { return };
        let exited = g.process.exited();
        let timed_out = g.stopping.is_some_and(|(t, _)| crate::platform::seconds() - t > STOP_SAVE);
        if timed_out {
            g.process.kill();
            g.exit_reason.get_or_insert(("error".into(), Some("The game could not be saved before it stopped.".into())));
        }
        if let Some(code) = exited.or(timed_out.then_some(-1)) {
            self.ended(code);
        }
    }

    fn line(&mut self, line: &str) {
        let (special, body) = match line.strip_prefix('*') {
            Some(b) => (true, b),
            None => (false, line),
        };
        let m: Value = match serde_json::from_str(body) {
            Ok(m) => m,
            Err(_) => {
                let cut: String = line.chars().take(200).collect();
                self.diag(format!("offline engine sent a line that is not JSON: {cut}"));
                return;
            }
        };
        let Some(g) = &mut self.game else { return };
        if special {
            match m.get("msg").and_then(Value::as_str).unwrap_or("") {
                "flush_messages" => {
                    g.queueing = true;
                    let batch = std::mem::take(&mut g.pending);
                    for m in batch {
                        self.emit(m);
                    }
                }
                "exit_reason" => {
                    g.exit_reason = Some((
                        m.get("type").and_then(Value::as_str).unwrap_or("unknown").to_string(),
                        m.get("message").and_then(Value::as_str).map(str::to_string),
                    ));
                }
                "milestone" => host::note_save(&g.save_dir, &m),
                // the morgue's name, in crawl's morgue directory under the save directory (initfile.cc
                // `reset_paths`); the character dump a save or a `#` writes is no game's end
                "dump" => {
                    let filename = m.get("filename").and_then(Value::as_str).filter(|f| !f.is_empty() && !f.contains(['/', '\\']));
                    if let (Some("morgue"), Some(f)) = (m.get("type").and_then(Value::as_str), filename) {
                        g.dump = Some(format!("{}/morgue/{f}", g.save_dir));
                    }
                }
                // a stop's save is done: the web's engine is terminated with its game saved
                "checkpoint" => {
                    if g.stopping.is_some_and(|(_, how)| how == Hangup::Checkpoint) {
                        g.process.kill();
                        g.exit_reason = Some(("saved".into(), None));
                        self.ended(0);
                    }
                }
                _ => {}
            }
            return;
        }
        if !g.mapped && m.get("msg").and_then(Value::as_str) == Some("map") {
            g.mapped = true;
            log::info!("the offline game drew its first map");
        }
        if g.queueing {
            g.pending.push(m);
        } else {
            self.emit(m);
        }
    }

    fn ended(&mut self, code: i32) {
        let Some(mut g) = self.game.take() else { return };
        let mut batch: Vec<Value> = g.held.take().unwrap_or_default();
        batch.append(&mut g.pending);
        for m in batch {
            self.push(ConnEvent::Message(m));
        }
        let (kind, mut message) = match (g.stopping.is_some(), g.exit_reason.take()) {
            // a hangup's save ends the game as crawl's own "saved"
            (true, Some((k, m))) if k != "unknown" && k != "error" => (k, m),
            (true, None) | (true, Some(_)) if code == 0 => ("saved".into(), None),
            (_, Some((k, m))) if k != "unknown" => (k, m),
            _ => (if code == 0 { "quit".into() } else { "crash".into() }, None),
        };
        // a crash or an error goes to the log whole (logcat on Android, where nothing else shows
        // it), and the dialog shows its first line when crawl said nothing itself
        if kind == "crash" || kind == "error" {
            if let Some(report) = g.process.crash_report() {
                log::error!("the offline game stopped ({kind}, exit {code}):\n{report}");
                if message.as_deref().is_none_or(|m| m.trim().is_empty()) {
                    message = crash_headline(&report);
                }
            } else {
                log::error!("the offline game stopped ({kind}, exit {code}) with no report");
            }
        }
        log::info!("the offline game ended: {kind}{}", message.as_deref().map(|m| format!(" ({})", m.trim())).unwrap_or_default());
        let mut ended = json!({ "msg": "game_ended", "reason": kind });
        if let Some(m) = message {
            ended["message"] = m.into();
        }
        if let Some(d) = g.dump.take() {
            ended["dump"] = d.into();
        }
        self.emit(json!({ "msg": "go_lobby" }));
        self.emit(ended);
        drop(g);
        if self.logged_in {
            self.send_game_links();
        }
    }
}

/// Crawl's output in pieces to its lines: `chunk` goes after the line still coming (`partial`),
/// and every line it ends is decoded whole, so a character cut between two of crawl's datagrams
/// comes out as it was sent. Only the new piece is searched for the newline: a long line (a
/// level's map, a long menu) arrives in hundreds of pieces, and joining and splitting the whole
/// line again for each one cost the frame time that grew with the square of its length.
fn split_lines(partial: &mut Vec<u8>, chunk: &[u8], lines: &mut Vec<String>) {
    let mut rest = chunk;
    while let Some(i) = rest.iter().position(|&b| b == b'\n') {
        partial.extend_from_slice(&rest[..i]);
        if !partial.is_empty() {
            lines.push(String::from_utf8_lossy(partial).into_owned());
        }
        partial.clear();
        rest = &rest[i + 1..];
    }
    partial.extend_from_slice(rest);
}

/// What crawl itself says, held back until the client has its gamedata; the lobby's own
/// messages are not.
fn is_game_output(m: &Value) -> bool {
    !matches!(
        m.get("msg").and_then(Value::as_str),
        Some(
            "game_started"
                | "game_client"
                | "game_ended"
                | "go_lobby"
                | "set_game_links"
                | "login_success"
                | "login_cookie"
                | "rcfile_contents"
                | "register_fail"
        )
    )
}

impl Transport for OfflineServer {
    fn send(&mut self, text: String) {
        if self.closed {
            return;
        }
        match serde_json::from_str::<Value>(&text) {
            Ok(m) => self.receive(m),
            Err(e) => self.diag(format!("offline: a message that is not JSON: {e}")),
        }
    }

    fn close(&mut self) {
        self.stop();
        // the game saves on its own time; the app waits for it on the way out (shutdown)
        if let Some(g) = self.game.take() {
            g.process.finish(STOP_SAVE);
        }
        self.closed = true;
        self.push(ConnEvent::Closed { code: 1000, reason: String::new() });
    }

    fn poll(&mut self, out: &mut Vec<ConnEvent>) {
        if !self.greeted && !self.closed {
            self.greeted = true;
            out.push(ConnEvent::Open);
            self.emit(json!({ "msg": "lobby_clear" }));
            self.emit(json!({ "msg": "lobby_complete" }));
        }
        self.pump();
        if let Ok(mut o) = self.out.lock() {
            out.append(&mut o);
        }
        if self.game.as_ref().is_some_and(|g| g.stopping.is_some() || g.held.is_some()) {
            (self.wake)();
        }
    }

    fn reopen(&mut self) {
        self.closed = false;
        self.greeted = false;
    }
}

impl Drop for OfflineServer {
    fn drop(&mut self) {
        if self.game.is_some() && !self.closed {
            self.close();
        }
    }
}

/// Whether this build plays offline: a channel is installed, or can be downloaded ([`channels`]).
pub fn available() -> bool {
    !host::channels().is_empty()
}

/// Offline gamedata is read from the engine (or the page's memory), not fetched by the session.
pub fn gamedata_base() -> String {
    "offline:".into()
}

pub fn gamedata_file(version: &str, file: &str) -> Result<Vec<u8>, String> {
    host::gamedata_file(version, file)
}

pub fn connect(wake: Wake) -> Box<dyn Transport> {
    if host::builds().is_empty() {
        return Box::new(Missing { told: false });
    }
    Box::new(OfflineServer::new(wake))
}

/// Find the engine before the app starts. Natively that is a look at the disk; on the web the
/// page's engine pointer is fetched, so call it before the front end asks [`available`].
pub async fn init() {
    #[cfg(target_arch = "wasm32")]
    web::init().await;
}

/// A connection where this build has no engine: it closes at once, saying so.
struct Missing {
    told: bool,
}

impl Transport for Missing {
    fn send(&mut self, _text: String) {}
    fn close(&mut self) {}
    fn poll(&mut self, out: &mut Vec<ConnEvent>) {
        if !self.told {
            self.told = true;
            out.push(ConnEvent::Closed { code: 1011, reason: "this build has no offline engine".into() });
        }
    }
    fn reopen(&mut self) {
        self.told = false;
    }
}

type SaveReply = Box<dyn FnOnce(Option<String>) + Send>;
type MorguesReply = Box<dyn FnOnce(Vec<DeviceMorgue>) + Send>;

/// A morgue a game on this device left, read whole.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct DeviceMorgue {
    /// `morgue-Kai-20261025-153000.txt`
    pub file: String,
    pub text: String,
}

/// Every morgue an offline profile's games left on this device, in every slot it has played in:
/// crawl writes one as a game ends (end.cc) into the `morgue/` folder under its save folder.
pub fn morgues(profile: &str, reply: impl FnOnce(Vec<DeviceMorgue>) + Send + 'static) {
    host::morgues(profile, Box::new(reply));
}

/// The morgue an offline game's end named (`game_ended` `dump`), read from this device.
pub fn read_dump(dump: &str, reply: impl FnOnce(Option<String>) + Send + 'static) {
    host::read_dump(dump, Box::new(reply));
}

#[cfg(not(target_arch = "wasm32"))]
use native as host;
#[cfg(target_arch = "wasm32")]
use web as host;

/// The lines of crawl the device plays offline: its newest release, and its development.
pub const CHANNELS: [&str; 2] = ["stable", "trunk"];

/// One channel on this device: the build it plays, and the newer one published.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelState {
    /// `stable` or `trunk` ([`CHANNELS`]).
    pub channel: String,
    /// The build its games play: installed on this device, or (the web, online) served.
    pub installed: Option<Build>,
    /// A published build to download: newer than the installed one, or the first.
    pub update: Option<Build>,
    /// The bytes that download takes.
    pub size: u64,
    /// The download under way, in percent.
    pub progress: Option<u8>,
    /// Whether the installed build plays with no connection.
    pub kept: bool,
    /// Why the last download or look for updates failed.
    pub error: Option<String>,
    /// Whether this device can download the channel at all (Android runs only the crawl its APK
    /// ships).
    pub downloadable: bool,
}

impl ChannelState {
    /// Whether a newer build waits beside the one kept: an update. On the web a channel not
    /// downloaded plays from the network, and its download is the first, not an update.
    pub fn has_update(&self) -> bool {
        self.kept && self.installed.is_some() && self.update.is_some()
    }
}

/// Every channel this device has or can download, in [`CHANNELS`] order.
pub fn channels() -> Vec<ChannelState> {
    host::channels()
}

/// Download a channel's [`ChannelState::update`] and play it from then on: the first install, or
/// an update. It runs in the background; `wake` is called as it goes.
pub fn download(channel: &str, wake: Wake) {
    host::download(channel, wake)
}

/// Look again for what is published (at most every few minutes): [`channels`] shows it once
/// it lands, and `wake` is called.
pub fn check_updates(wake: Wake) {
    host::check_updates(wake)
}

/// The builds this device plays now, one a channel.
pub fn builds() -> Vec<Build> {
    host::builds()
}

/// The character waiting in a profile's save for a build, in the lobby's words ("Kai, a level 3
/// Minotaur Berserker of Trog"); none when there is no save.
pub fn save_info(build: &Build, profile: &str, reply: impl FnOnce(Option<String>) + Send + 'static) {
    host::save_info(build, profile, Box::new(reply));
}

#[cfg(not(target_arch = "wasm32"))]
mod native;

#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(test)]
mod tests {
    use super::{crash_headline, split_lines};

    #[test]
    fn crawls_output_is_cut_into_lines_where_its_newlines_are() {
        // "·" (two bytes) cut between two datagrams, a line in three pieces, an empty line
        let text = "{\"g\":\"·\"}\n\n{\"msg\":\"map\"}\n{\"tail";
        let bytes = text.as_bytes();
        let cut = text.find('·').unwrap() + 1;
        let mut partial = Vec::new();
        let mut lines = Vec::new();
        for piece in [&bytes[..cut], &bytes[cut..cut + 4], &bytes[cut + 4..]] {
            split_lines(&mut partial, piece, &mut lines);
        }
        assert_eq!(lines, ["{\"g\":\"·\"}", "{\"msg\":\"map\"}"]);
        assert_eq!(partial, b"{\"tail");
    }

    #[test]
    fn a_long_line_in_many_pieces_costs_its_length_once() {
        // a level's map: half a megabyte in crawl's 2048-byte datagrams
        let line = format!("{{\"msg\":\"map\",\"cells\":\"{}\"}}\n", "x".repeat(512 * 1024));
        let mut partial = Vec::new();
        let mut lines = Vec::new();
        let t = std::time::Instant::now();
        for piece in line.as_bytes().chunks(2048) {
            split_lines(&mut partial, piece, &mut lines);
        }
        assert_eq!(lines.len(), 1);
        assert!(partial.is_empty());
        assert!(t.elapsed() < std::time::Duration::from_millis(200), "{:?}", t.elapsed());
    }

    #[test]
    fn a_crash_report_is_headed_by_its_first_line_that_says_something() {
        assert_eq!(crash_headline("\n  \ncrawl was stopped by signal 11 (SIGSEGV)\nmore").as_deref(), Some("crawl was stopped by signal 11 (SIGSEGV)"));
        assert_eq!(crash_headline("--- /x/crash-a.txt\nASSERT(foo) in 'x.cc' at line 3 failed.").as_deref(), Some("ASSERT(foo) in 'x.cc' at line 3 failed."));
        assert_eq!(crash_headline(" \n"), None);
        let long = "x".repeat(400);
        assert_eq!(crash_headline(&long).map(|l| l.chars().count()), Some(161));
    }
}
