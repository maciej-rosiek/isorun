//! The web: the WebAssembly crawl in a Web Worker, through the page's `isorunEngine` module
//! (`native/web/engine-bridge.ts`, which runs `native/web/engine/worker.ts`).

use super::*;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[wasm_bindgen]
extern "C" {
    /// The build the page serves (`<engine base>/stable/engine.json`), as JSON: `{id, label,
    /// commit, build, gamedata, saveDir, version, base}`; null when there is none.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = channel)]
    fn js_channel() -> Result<js_sys::Promise, JsValue>;
    /// The save waiting in a save folder (an IndexedDB database), in the lobby's words, or null.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = saveInfo)]
    fn js_save_info(dir: &str) -> Result<js_sys::Promise, JsValue>;
    /// The device's copy of the engine: `ready`, the percent coming down, or empty.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = kept)]
    fn js_kept() -> Result<String, JsValue>;
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = noteSave)]
    fn js_note_save(dir: &str, fields: &str) -> Result<(), JsValue>;
    /// Start crawl in a worker: `{control(json), keys(text), terminate(), retire()}`.
    #[wasm_bindgen(catch, js_namespace = isorunEngine, js_name = launch)]
    fn js_launch(
        save_dir: &str,
        args: &str,
        rc: &str,
        on_output: &js_sys::Function,
        on_exit: &js_sys::Function,
        on_error: &js_sys::Function,
    ) -> Result<JsValue, JsValue>;
}

struct Channel {
    build: Build,
    /// Where its gamedata is served: `<engine base>gamedata/<version>/`.
    gamedata_url: String,
    /// The slot's save folder (`/crawl-0.34`), before the profile's suffix.
    save_dir: String,
}

// The page has one thread: the state lives in thread-locals, the platform's Send bounds are
// met by what is behind them.
thread_local! {
    static CHANNEL: RefCell<Option<Rc<Channel>>> = const { RefCell::new(None) };
    static GAMEDATA: RefCell<Gamedata> = RefCell::new(Gamedata::default());
}

#[derive(Default)]
struct Gamedata {
    version: String,
    files: HashMap<String, Vec<u8>>,
    requests: Vec<(String, crate::platform::http::Request)>,
    error: Option<String>,
}

pub(super) async fn init() {
    let Ok(promise) = js_channel() else {
        log::info!("no isorunEngine on the page: no offline play");
        return;
    };
    let Ok(value) = wasm_bindgen_futures::JsFuture::from(promise).await else { return };
    let Some(text) = value.as_string() else { return };
    let Ok(c) = serde_json::from_str::<Value>(&text) else { return };
    let s = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let build = Build { channel: "stable".into(), version: s("gamedata"), crawl_version: s("version") };
    let channel = Channel { gamedata_url: format!("{}gamedata/{}/", s("base"), build.version), save_dir: s("saveDir"), build };
    CHANNEL.with(|ch| *ch.borrow_mut() = Some(Rc::new(channel)));
}

fn channel() -> Option<Rc<Channel>> {
    CHANNEL.with(|c| c.borrow().clone())
}

pub(super) fn builds() -> Vec<Build> {
    channel().map(|c| vec![c.build.clone()]).unwrap_or_default()
}

pub(super) fn channels() -> Vec<ChannelState> {
    let kept = js_kept().ok();
    let progress = kept.as_deref().and_then(|k| k.parse().ok());
    builds()
        .into_iter()
        .map(|b| ChannelState { channel: b.channel.clone(), installed: Some(b), kept: kept.as_deref() == Some("ready"), progress, ..Default::default() })
        .collect()
}

pub(super) fn download(_channel: &str, _wake: Wake) {}

pub(super) fn check_updates(_wake: Wake) {}

/// The profile's save folder (channels.ts `profileSaveDir`).
fn profile_save_dir(c: &Channel, user: &str) -> String {
    let p = user.to_lowercase();
    if p == crate::servers::DEFAULT_PROFILE.to_lowercase() {
        c.save_dir.clone()
    } else {
        format!("{}~{p}", c.save_dir)
    }
}

pub(super) fn save_info(_b: &Build, user: &str, reply: SaveReply) {
    let Some(c) = channel() else { return reply(None) };
    let Ok(promise) = js_save_info(&profile_save_dir(&c, user)) else { return reply(None) };
    wasm_bindgen_futures::spawn_local(async move {
        let found = wasm_bindgen_futures::JsFuture::from(promise).await.ok().and_then(|v| v.as_string());
        reply(found);
    });
}

pub(super) fn note_save(save_dir: &str, fields: &Value) {
    let _ = js_note_save(save_dir, &fields.to_string());
}

/// Fetch the build's gamedata into memory (the session reads it with `gamedata_file`); false
/// while it is on its way.
pub(super) fn gamedata_ready(version: &str, wake: Wake) -> bool {
    let Some(c) = channel() else { return true };
    GAMEDATA.with(|g| {
        let mut g = g.borrow_mut();
        if g.version == version && g.error.is_none() && g.requests.is_empty() && !g.files.is_empty() {
            return true;
        }
        *g = Gamedata { version: version.to_string(), ..Default::default() };
        for f in isorun_gamedata::gamedata_files() {
            let wake = wake.clone();
            let request = crate::platform::http::get(&format!("{}{f}", c.gamedata_url), move || wake());
            g.requests.push((f, request));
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
        if let Some(e) = &g.error {
            return Some(Err(e.clone()));
        }
        g.requests.is_empty().then(|| Ok(g.version.clone()))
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

pub(super) fn launch(_b: &Build, user: &str, extra: Vec<String>, rc: &str, wake: Wake) -> Result<(Box<dyn Process>, String), String> {
    let c = channel().ok_or("no offline engine")?;
    let save_dir = profile_save_dir(&c, user);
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
    let handle = js_launch(&save_dir, &args, rc, on_output.as_ref().unchecked_ref(), on_exit.as_ref().unchecked_ref(), on_error.as_ref().unchecked_ref())
        .map_err(|e| format!("{e:?}"))?;
    Ok((Box::new(Worker { handle, inbox, _callbacks: [on_output, on_exit, on_error] }), save_dir))
}
