//! The web: the WebAssembly crawl in a Web Worker, through the page's `isorunEngine` module
//! (`native/web/engine-bridge.ts`, which runs `native/web/engine/worker.ts`).

use super::*;
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[wasm_bindgen]
extern "C" {
    /// The engine base, `<origin>/engine/`.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = base)]
    fn js_base() -> Result<String, JsValue>;
    /// Resolves once the channels' pointers are read as the page opens.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = loaded)]
    fn js_loaded() -> Result<js_sys::Promise, JsValue>;
    /// Every channel the page plays or can download, as JSON (channels.ts `ChannelView[]`).
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = channels)]
    fn js_channels() -> Result<String, JsValue>;
    /// Read the channels' pointers again.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = refresh)]
    fn js_refresh() -> Result<js_sys::Promise, JsValue>;
    /// Keep a channel's published build on this device; `on_progress` is called as it comes down.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = download)]
    fn js_download(channel: &str, on_progress: &js_sys::Function) -> Result<js_sys::Promise, JsValue>;
    /// The save waiting in a save folder (an IndexedDB database), in the lobby's words, or null.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = saveInfo)]
    fn js_save_info(dir: &str) -> Result<js_sys::Promise, JsValue>;
    /// Every morgue an offline profile's games left on this device, as JSON `[{file, text}]`.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = morgues)]
    fn js_morgues(profile: &str) -> Result<js_sys::Promise, JsValue>;
    /// The morgue a game's end named (`game_ended` `dump`), or null.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = readDump)]
    fn js_read_dump(dump: &str) -> Result<js_sys::Promise, JsValue>;
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = noteSave)]
    fn js_note_save(dir: &str, fields: &str) -> Result<(), JsValue>;
    /// Start a build (its directory under `builds/`) in a worker: `{control(json), keys(text),
    /// terminate(), retire()}`.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = launch)]
    fn js_launch(
        build: &str,
        save_dir: &str,
        args: &str,
        rc: &str,
        on_output: &js_sys::Function,
        on_exit: &js_sys::Function,
        on_error: &js_sys::Function,
    ) -> Result<JsValue, JsValue>;
}

/// One build as the page plays it (channels.ts `BuildView`).
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BuildView {
    /// Its directory under the engine base's `builds/`.
    build: String,
    gamedata: String,
    version: String,
    /// The slot's save folder (`/crawl-0.34`), before the profile's suffix.
    save_dir: String,
}

/// A channel as the page tells it (channels.ts `ChannelView`).
#[derive(Deserialize)]
struct ChannelView {
    channel: String,
    plays: Option<BuildView>,
    update: Option<BuildView>,
    size: u64,
    kept: bool,
    progress: Option<f64>,
    error: Option<String>,
    downloadable: bool,
}

impl BuildView {
    fn build(&self, channel: &str) -> Build {
        Build { channel: channel.into(), version: self.gamedata.clone(), crawl_version: self.version.clone() }
    }
}

/// How often [`check_updates`] reads the pointers again.
const CHECK_EVERY: f64 = 600.0;

// The page has one thread: the state lives in thread-locals, the platform's Send bounds are
// met by what is behind them.
thread_local! {
    static BASE: RefCell<String> = const { RefCell::new(String::new()) };
    static CHECKED: RefCell<Option<f64>> = const { RefCell::new(None) };
    static GAMEDATA: RefCell<Gamedata> = RefCell::new(Gamedata::default());
}

#[derive(Default)]
struct Gamedata {
    version: String,
    files: HashMap<String, Vec<u8>>,
    requests: Vec<(String, crate::platform::http::Request)>,
    /// The `@2x` atlases asked for too: a build without them is no error.
    optional: Vec<(String, crate::platform::http::Request)>,
    error: Option<String>,
}

pub(super) async fn init() {
    let (Ok(base), Ok(loaded)) = (js_base(), js_loaded()) else {
        log::info!("no isorunEngine on the page: no offline play");
        return;
    };
    BASE.with(|b| *b.borrow_mut() = base);
    let _ = wasm_bindgen_futures::JsFuture::from(loaded).await;
    CHECKED.with(|c| *c.borrow_mut() = Some(crate::platform::seconds()));
}

fn views() -> Vec<ChannelView> {
    js_channels().ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// The build a channel plays now, for a build the lobby offered.
fn playing(b: &Build) -> Option<BuildView> {
    views().into_iter().find(|v| v.channel == b.channel).and_then(|v| v.plays).filter(|p| p.gamedata == b.version)
}

pub(super) fn builds() -> Vec<Build> {
    views().into_iter().filter_map(|v| v.plays.map(|p| p.build(&v.channel))).collect()
}

pub(super) fn channels() -> Vec<ChannelState> {
    views()
        .into_iter()
        .map(|v| ChannelState {
            installed: v.plays.map(|p| p.build(&v.channel)),
            update: v.update.map(|u| u.build(&v.channel)),
            size: v.size,
            progress: v.progress.map(|p| p.clamp(0.0, 100.0) as u8),
            kept: v.kept,
            error: v.error,
            downloadable: v.downloadable,
            channel: v.channel,
        })
        .collect()
}

pub(super) fn download(channel: &str, wake: Wake) {
    let on_progress = Closure::<dyn FnMut()>::new({
        let wake = wake.clone();
        move || wake()
    });
    let Ok(promise) = js_download(channel, on_progress.as_ref().unchecked_ref()) else { return };
    wasm_bindgen_futures::spawn_local(async move {
        let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
        drop(on_progress);
        wake();
    });
}

pub(super) fn check_updates(wake: Wake) {
    let now = crate::platform::seconds();
    let due = CHECKED.with(|c| {
        let mut c = c.borrow_mut();
        let due = c.is_none_or(|t| now - t >= CHECK_EVERY);
        if due {
            *c = Some(now);
        }
        due
    });
    if !due {
        return;
    }
    let Ok(promise) = js_refresh() else { return };
    wasm_bindgen_futures::spawn_local(async move {
        let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
        wake();
    });
}

/// The profile's save folder (channels.ts `profileSaveDir`).
fn profile_save_dir(b: &BuildView, user: &str) -> String {
    let p = user.to_lowercase();
    if p == crate::servers::DEFAULT_PROFILE.to_lowercase() {
        b.save_dir.clone()
    } else {
        format!("{}~{p}", b.save_dir)
    }
}

pub(super) fn save_info(b: &Build, user: &str, reply: SaveReply) {
    let Some(b) = playing(b) else { return reply(None) };
    let Ok(promise) = js_save_info(&profile_save_dir(&b, user)) else { return reply(None) };
    wasm_bindgen_futures::spawn_local(async move {
        let found = wasm_bindgen_futures::JsFuture::from(promise).await.ok().and_then(|v| v.as_string());
        reply(found);
    });
}

pub(super) fn morgues(profile: &str, reply: MorguesReply) {
    let Ok(promise) = js_morgues(profile) else { return reply(Vec::new()) };
    wasm_bindgen_futures::spawn_local(async move {
        let json = wasm_bindgen_futures::JsFuture::from(promise).await.ok().and_then(|v| v.as_string());
        reply(json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default());
    });
}

pub(super) fn read_dump(dump: &str, reply: SaveReply) {
    let Ok(promise) = js_read_dump(dump) else { return reply(None) };
    wasm_bindgen_futures::spawn_local(async move {
        reply(wasm_bindgen_futures::JsFuture::from(promise).await.ok().and_then(|v| v.as_string()));
    });
}

pub(super) fn note_save(save_dir: &str, fields: &Value) {
    let _ = js_note_save(save_dir, &fields.to_string());
}

/// Fetch the build's gamedata into memory (the session reads it with `gamedata_file`); false
/// while it is on its way.
pub(super) fn gamedata_ready(version: &str, wake: Wake) -> bool {
    let url = BASE.with(|b| format!("{}gamedata/{version}/", b.borrow()));
    GAMEDATA.with(|g| {
        let mut g = g.borrow_mut();
        if g.version == version && g.error.is_none() && g.requests.is_empty() && g.optional.is_empty() && !g.files.is_empty() {
            return true;
        }
        *g = Gamedata { version: version.to_string(), ..Default::default() };
        for f in isorun_gamedata::gamedata_files() {
            let wake = wake.clone();
            let request = crate::platform::http::get(&format!("{url}{f}"), move || wake());
            g.requests.push((f, request));
        }
        for f in isorun_gamedata::fine_atlas_files() {
            let wake = wake.clone();
            // `@` spelled `%40`: Cloudflare's static assets answer `@` with a redirect to `%40`
            // that drops the `/engine/` the engine is served under
            let request = crate::platform::http::get(&format!("{url}{}", f.replace('@', "%40")), move || wake());
            g.optional.push((f, request));
        }
        false
    })
}

/// The fetch's end: the version once every file is in, or why it failed; none while it runs.
pub(super) fn gamedata_status() -> Option<Result<String, String>> {
    GAMEDATA.with(|g| {
        let mut g = g.borrow_mut();
        let g = &mut *g;
        let mut i = 0;
        while i < g.requests.len() {
            match g.requests[i].1.take() {
                Some(Ok(bytes)) => {
                    let (name, _) = g.requests.swap_remove(i);
                    g.files.insert(name, bytes);
                }
                Some(Err(e)) => {
                    g.requests.swap_remove(i);
                    g.error.get_or_insert(e);
                }
                None => i += 1,
            }
        }
        let mut i = 0;
        while i < g.optional.len() {
            match g.optional[i].1.take() {
                Some(result) => {
                    let (name, _) = g.optional.swap_remove(i);
                    if let Ok(bytes) = result {
                        g.files.insert(name, bytes);
                    }
                }
                None => i += 1,
            }
        }
        if let Some(e) = &g.error {
            return Some(Err(e.clone()));
        }
        (g.requests.is_empty() && g.optional.is_empty()).then(|| Ok(g.version.clone()))
    })
}

pub(super) fn gamedata_file(version: &str, file: &str) -> Result<Vec<u8>, String> {
    GAMEDATA.with(|g| {
        let g = g.borrow();
        if g.version != version {
            return Err(format!("no gamedata {version}"));
        }
        g.files.get(file).cloned().ok_or_else(|| format!("no gamedata {version}/{file}"))
    })
}

#[derive(Default)]
struct Inbox {
    output: VecDeque<Output>,
    exit: Option<i32>,
}

struct Worker {
    handle: JsValue,
    inbox: Rc<RefCell<Inbox>>,
    _callbacks: [Closure<dyn FnMut(JsValue)>; 3],
}

impl Worker {
    fn call(&self, name: &str, arg: Option<&str>) {
        let Ok(f) = js_sys::Reflect::get(&self.handle, &name.into()) else { return };
        let Ok(f) = f.dyn_into::<js_sys::Function>() else { return };
        let _ = match arg {
            Some(a) => f.call1(&self.handle, &a.into()),
            None => f.call0(&self.handle),
        };
    }
}

impl Process for Worker {
    fn control(&mut self, json: &str) {
        self.call("control", Some(json));
    }
    fn keys(&mut self, text: &str) {
        self.call("keys", Some(text));
    }
    fn poll(&mut self, out: &mut Vec<Output>) {
        out.extend(self.inbox.borrow_mut().output.drain(..));
    }
    fn exited(&mut self) -> Option<i32> {
        self.inbox.borrow().exit
    }
    fn hangup(&mut self) -> Hangup {
        // the engine holds the request until the player has control (tileweb.cc
        // `_maybe_checkpoint`), and its commit reaches IndexedDB before the `*checkpoint` line
        self.control(r#"{"msg":"checkpoint"}"#);
        Hangup::Checkpoint
    }
    fn kill(&mut self) {
        self.call("terminate", None);
    }
    fn retire(&mut self) {
        // the worker outlives this connection until its save is in (or a few seconds pass)
        self.call("retire", None);
    }
}

pub(super) fn launch(b: &Build, user: &str, extra: Vec<String>, rc: &str, wake: Wake) -> Result<(Box<dyn Process>, String), String> {
    let build = playing(b).ok_or("no offline engine")?;
    let save_dir = profile_save_dir(&build, user);
    // the rc file is put in place by the bridge (rc.ts RC_PATH) when there is one
    let mut args: Vec<String> = vec!["-headless".into(), "-webtiles-socket".into(), "bridge".into(), "-name".into(), user.into()];
    args.extend(extra);
    let inbox = Rc::new(RefCell::new(Inbox::default()));
    let (i, w) = (inbox.clone(), wake.clone());
    let on_output = Closure::<dyn FnMut(JsValue)>::new(move |text: JsValue| {
        if let Some(t) = text.as_string() {
            i.borrow_mut().output.push_back(Output::Bytes(t.into_bytes()));
        }
        w();
    });
    let (i, w) = (inbox.clone(), wake.clone());
    let on_exit = Closure::<dyn FnMut(JsValue)>::new(move |code: JsValue| {
        i.borrow_mut().exit = Some(code.as_f64().unwrap_or(-1.0) as i32);
        w();
    });
    let (i, w) = (inbox.clone(), wake);
    let on_error = Closure::<dyn FnMut(JsValue)>::new(move |message: JsValue| {
        let mut i = i.borrow_mut();
        i.output.push_back(Output::Error(format!("offline engine: {}", message.as_string().unwrap_or_default())));
        i.output.push_back(Output::Bytes(
            format!("*{}\n", json!({ "msg": "exit_reason", "type": "error", "message": message.as_string().unwrap_or_default() })).into_bytes(),
        ));
        i.exit = Some(-1);
        w();
    });
    let args = serde_json::to_string(&args).unwrap_or_default();
    let handle =
        js_launch(&build.build, &save_dir, &args, rc, on_output.as_ref().unchecked_ref(), on_exit.as_ref().unchecked_ref(), on_error.as_ref().unchecked_ref())
            .map_err(|e| format!("{e:?}"))?;
    Ok((Box::new(Worker { handle, inbox, _callbacks: [on_output, on_exit, on_error] }), save_dir))
}
