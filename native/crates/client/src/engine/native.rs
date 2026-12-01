//! The desktop and Android: crawl as a child process.

use super::*;
use crate::servers::DEFAULT_PROFILE;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use store::{Pointer, Store};

mod store;

/// One engine build on this device.
#[derive(Clone, Debug)]
pub struct Install {
    /// Where crawl runs: its `dat`, `docs` and `settings` are here.
    pub dir: PathBuf,
    pub crawl: PathBuf,
    /// The client's files for this build (`gamedata/<version>` of a server).
    pub gamedata: PathBuf,
    /// The build's name: a published one's (`engine.json` `build`, its commit and recipe), or
    /// the commit of one built here or shipped in a package.
    pub id: String,
    pub build: Build,
}

fn read_install(dir: &Path) -> Option<Install> {
    let info: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("engine.json")).ok()?).ok()?;
    let version = info.get("gamedata").or(info.get("commit"))?.as_str()?.to_string();
    let crawl = crawl_binary(dir);
    let gamedata = dir.join("gamedata").join(&version);
    (crawl.exists() && gamedata.exists()).then(|| Install {
        dir: dir.to_path_buf(),
        crawl,
        gamedata,
        id: info.get("build").and_then(Value::as_str).unwrap_or(&version).to_string(),
        build: Build {
            channel: info.get("channel").and_then(Value::as_str).unwrap_or("stable").to_string(),
            crawl_version: info.get("version").and_then(Value::as_str).unwrap_or(&version).to_string(),
            version,
        },
    })
}

/// Where an install's binary is. Android runs no file from the app's data (its folder is
/// mounted noexec), only from the native library folder the APK's `lib/<abi>/` is unpacked
/// into: crawl is shipped there as `libcrawl.so`, beside this library.
fn crawl_binary(dir: &Path) -> PathBuf {
    #[cfg(target_os = "android")]
    if let Some(lib) = own_library_dir() {
        let _ = dir;
        return lib.join("libcrawl.so");
    }
    dir.join(if cfg!(windows) { "crawl.exe" } else { "crawl" })
}

/// The folder this library was loaded from (the APK's native library folder).
#[cfg(target_os = "android")]
fn own_library_dir() -> Option<PathBuf> {
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    let here = own_library_dir as fn() -> Option<PathBuf> as *const libc::c_void;
    if unsafe { libc::dladdr(here, &mut info) } == 0 || info.dli_fname.is_null() {
        return None;
    }
    let path = unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }.to_string_lossy().into_owned();
    Path::new(&path).parent().map(Path::to_path_buf)
}

/// A checkout's native build (`engine/native.sh`, in `engine/.work/stable`).
fn checkout_install() -> Option<Install> {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../engine");
    // the staged folder first: it is what a package ships
    if let Some(i) = read_install(&engine.join("dist/native/host/engine")) {
        return Some(i);
    }
    let source = engine.join(".work/stable/crawl-ref/source");
    let crawl = source.join("crawl");
    if !crawl.exists() {
        return None;
    }
    let commit = std::fs::read_to_string(engine.join(".work/stable.commit")).ok()?.trim().to_string();
    let info: Value = std::fs::read_to_string(engine.join("dist/stable/engine.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let crawl_version = info.get("version").and_then(Value::as_str).unwrap_or("0.34").to_string();
    Some(Install {
        dir: source.clone(),
        crawl,
        gamedata: source.join("webserver/game_data/static"),
        id: commit.clone(),
        build: Build { channel: "stable".into(), version: commit, crawl_version },
    })
}

/// The engine the app came with, if there is one: what a package ships beside it, Android's,
/// or a checkout's own build.
pub fn bundled() -> Option<&'static Install> {
    static INSTALL: OnceLock<Option<Install>> = OnceLock::new();
    INSTALL
        .get_or_init(|| {
            if let Some(d) = std::env::var_os("ISORUN_ENGINE_DIR") {
                return read_install(Path::new(&d));
            }
            #[cfg(target_os = "android")]
            if let Some(i) = crate::platform::storage::data_dir().and_then(|d| read_install(&d.join("engine"))) {
                return Some(i);
            }
            let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("engine")));
            beside.and_then(|d| read_install(&d)).or_else(checkout_install)
        })
        .as_ref()
}

/// How often the releases are asked what is published, and again after a look that failed.
const CHECK_EVERY: Duration = Duration::from_secs(10 * 60);
const CHECK_RETRY: Duration = Duration::from_secs(60);

/// A channel beyond the engine the app came with: its download, what is published of it, and the
/// work under way.
#[derive(Default)]
struct Channel {
    downloaded: Option<Install>,
    published: Option<Pointer>,
    progress: Option<u8>,
    download_error: Option<String>,
    check_error: Option<String>,
}

/// The channels, in [`CHANNELS`] order, and the downloads' store: none where this machine
/// downloads no engine (Android, macOS).
struct Host {
    store: Option<Store>,
    channels: Vec<Channel>,
    checking: bool,
    next_check: Option<Instant>,
}

impl Host {
    /// The install a channel plays: the newer of the app's own and the downloaded one.
    fn playing(&self, i: usize) -> Option<Install> {
        let own = bundled().filter(|b| b.build.channel == CHANNELS[i]).cloned();
        store::newest(own, self.channels[i].downloaded.clone())
    }
}

fn host() -> std::sync::MutexGuard<'static, Host> {
    static HOST: OnceLock<Mutex<Host>> = OnceLock::new();
    HOST.get_or_init(|| {
        let store = Store::of_app();
        let channels = CHANNELS.iter().map(|c| Channel { downloaded: store.as_ref().and_then(|s| s.current(c)), ..Default::default() }).collect();
        Mutex::new(Host { store, channels, checking: false, next_check: None })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

/// The installs games run from now: a channel's old build stays on the disk while one plays it.
static RUNNING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn running(dir: &Path) -> bool {
    RUNNING.lock().map(|r| r.iter().any(|d| d == dir)).unwrap_or(true)
}

/// The install of a build: a channel's current one, or the one a running game came from.
fn install_of(matches: impl Fn(&Build) -> bool) -> Option<Install> {
    let h = host();
    let mut installs: Vec<Install> = (0..CHANNELS.len()).filter_map(|i| h.playing(i)).collect();
    installs.extend(h.channels.iter().filter_map(|c| c.downloaded.clone()));
    drop(h);
    installs.into_iter().find(|i| matches(&i.build))
}

pub(super) fn builds() -> Vec<Build> {
    let h = host();
    (0..CHANNELS.len()).filter_map(|i| h.playing(i)).map(|i| i.build).collect()
}

pub(super) fn channels() -> Vec<ChannelState> {
    let h = host();
    let downloadable = h.store.is_some();
    CHANNELS
        .iter()
        .enumerate()
        .filter_map(|(i, name)| {
            let installed = h.playing(i);
            if installed.is_none() && !downloadable {
                return None;
            }
            let c = &h.channels[i];
            let update = c.published.as_ref().filter(|p| downloadable && installed.as_ref().is_none_or(|i| p.updates(i)));
            // a failed look matters only to a channel with nothing to play: an installed one plays on
            let error = c.download_error.clone().or_else(|| c.check_error.clone().filter(|_| installed.is_none()));
            Some(ChannelState {
                channel: name.to_string(),
                kept: installed.is_some(),
                installed: installed.map(|i| i.build),
                update: update.map(Pointer::to_build),
                size: update.map_or(0, |p| p.size),
                progress: c.progress,
                error,
                downloadable,
            })
        })
        .collect()
}

pub(super) fn download(channel: &str, wake: Wake) {
    let Some(i) = CHANNELS.iter().position(|c| *c == channel) else { return };
    let (store, pointer) = {
        let mut h = host();
        let Some(store) = h.store.clone() else { return };
        let c = &mut h.channels[i];
        let Some(pointer) = c.published.clone().filter(|_| c.progress.is_none()) else { return };
        c.progress = Some(0);
        c.download_error = None;
        (store, pointer)
    };
    wake();
    log::info!("downloading the {channel} engine {} ({}, {} bytes)", pointer.build, pointer.version, pointer.size);
    let work = wake.clone();
    let spawned = std::thread::Builder::new().name("engine download".into()).spawn(move || {
        let result = store.install(&pointer, &mut |percent| {
            host().channels[i].progress = Some(percent);
            work();
        });
        {
            let mut h = host();
            let c = &mut h.channels[i];
            c.progress = None;
            match result {
                Ok(install) => {
                    log::info!("the {} engine {} is installed in {}", CHANNELS[i], install.id, install.dir.display());
                    c.downloaded = Some(install);
                }
                Err(e) => {
                    log::warn!("the {} engine did not download: {e}", CHANNELS[i]);
                    c.download_error = Some(e);
                }
            }
        }
        store.sweep(CHANNELS[i], &running);
        work();
    });
    if let Err(e) = spawned {
        let mut h = host();
        h.channels[i].progress = None;
        h.channels[i].download_error = Some(format!("no thread to download on ({e})"));
        drop(h);
        wake();
    }
}

pub(super) fn check_updates(wake: Wake) {
    let store = {
        let mut h = host();
        let Some(store) = h.store.clone() else { return };
        if h.checking || h.next_check.is_some_and(|t| Instant::now() < t) {
            return;
        }
        h.checking = true;
        store
    };
    let spawned = std::thread::Builder::new().name("engine updates".into()).spawn(move || {
        let mut ok = true;
        for (i, channel) in CHANNELS.iter().enumerate() {
            let found = store.fetch_pointer(channel);
            let mut h = host();
            match found {
                Ok(p) => {
                    h.channels[i].published = p;
                    h.channels[i].check_error = None;
                }
                Err(e) => {
                    ok = false;
                    h.channels[i].check_error = Some(e);
                }
            }
        }
        let mut h = host();
        h.checking = false;
        h.next_check = Some(Instant::now() + if ok { CHECK_EVERY } else { CHECK_RETRY });
        drop(h);
        wake();
    });
    if spawned.is_err() {
        host().checking = false;
    }
}

pub(super) fn gamedata_file(version: &str, file: &str) -> Result<Vec<u8>, String> {
    let i = install_of(|b| b.version == version).ok_or_else(|| format!("no gamedata {version}"))?;
    if file.contains("..") {
        return Err(format!("no gamedata {version}/{file}"));
    }
    std::fs::read(i.gamedata.join(file)).map_err(|e| format!("{file}: {e}"))
}

/// The gamedata is on the disk: always ready.
pub(super) fn gamedata_ready(_version: &str, _wake: Wake) -> bool {
    true
}

pub(super) fn gamedata_status() -> Option<Result<String, String>> {
    None
}

/// Where a profile keeps its saves for a release (`channels.ts` `profileSaveDir`).
fn save_dir(slot: &str, profile: &str) -> PathBuf {
    let base = crate::platform::storage::data_dir().unwrap_or_else(std::env::temp_dir).join("saves");
    let p = profile.to_lowercase();
    base.join(if p == DEFAULT_PROFILE.to_lowercase() { format!("crawl-{slot}") } else { format!("crawl-{slot}~{p}") })
}

/// The save waiting in a profile's folder, in the lobby's words; none when there is no save.
pub(super) fn save_info(b: &Build, user: &str, reply: SaveReply) {
    let dir = save_dir(&b.slot(), user);
    let found = (|| {
        let file = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "cs"))?;
        let note = crate::platform::storage::get_raw(&format!("{SAVE_NOTE_KEY}{}", dir.display())).map(stored_text);
        Some(note.unwrap_or_else(|| file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()))
    })();
    reply(found);
}

/// Whether a slot's save folder (`save_dir`) is `profile`'s: `crawl-<slot>` for the default
/// profile, `crawl-<slot>~<profile>` for the others.
fn profile_owns(profile: &str, folder: &str) -> bool {
    let p = profile.to_lowercase();
    if !folder.starts_with("crawl-") {
        return false;
    }
    match folder.split_once('~') {
        Some((_, owner)) => p != DEFAULT_PROFILE.to_lowercase() && owner == p,
        None => p == DEFAULT_PROFILE.to_lowercase(),
    }
}

fn is_morgue_file(name: &str) -> bool {
    let Some(stem) = name.strip_prefix("morgue-").and_then(|n| n.strip_suffix(".txt")) else { return false };
    let b = stem.as_bytes();
    b.len() > 16 && b[b.len() - 16] == b'-' && b[b.len() - 7] == b'-' && b[b.len() - 15..].iter().enumerate().all(|(i, c)| i == 8 || c.is_ascii_digit())
}

/// Every morgue of `profile`'s, in every slot's save folder, read whole.
pub(super) fn morgues(profile: &str, reply: MorguesReply) {
    let base = crate::platform::storage::data_dir().unwrap_or_else(std::env::temp_dir).join("saves");
    let mut found = Vec::new();
    for folder in std::fs::read_dir(&base).into_iter().flatten().flatten() {
        if !profile_owns(profile, &folder.file_name().to_string_lossy()) {
            continue;
        }
        for file in std::fs::read_dir(folder.path().join("morgue")).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if !is_morgue_file(&name) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(file.path()) {
                found.push(DeviceMorgue { file: name, text: String::from_utf8_lossy(&bytes).into_owned() });
            }
        }
    }
    reply(found);
}

/// The morgue a game's end named: its path in the save folder, less `.txt`.
pub(super) fn read_dump(dump: &str, reply: SaveReply) {
    reply(std::fs::read(format!("{dump}.txt")).ok().map(|b| String::from_utf8_lossy(&b).into_owned()));
}

pub(super) fn note_save(save_dir: &str, fields: &Value) {
    if let Some(desc) = save_desc(fields) {
        crate::platform::storage::set_raw(&format!("{SAVE_NOTE_KEY}{save_dir}"), Some(&serde_json::to_string(&desc).unwrap_or_default()));
    }
}

/// The channel crawl talks over: its own Unix datagram socket, or (Windows) loopback UDP.
trait Socket: Send {
    fn send(&self, bytes: &[u8]) -> std::io::Result<()>;
    fn reader(&self) -> std::io::Result<Box<dyn FnMut(&mut [u8]) -> std::io::Result<usize> + Send>>;
}

#[cfg(unix)]
struct UnixSocket {
    socket: std::os::unix::net::UnixDatagram,
    crawl: Peer,
}

/// Where crawl's socket is: a socket file, or (Android) a name in the abstract namespace.
#[cfg(unix)]
#[derive(Clone)]
enum Peer {
    Path(PathBuf),
    #[cfg(any(target_os = "linux", target_os = "android"))]
    Abstract(std::os::unix::net::SocketAddr),
}

#[cfg(unix)]
impl Peer {
    fn send(&self, socket: &std::os::unix::net::UnixDatagram, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Peer::Path(p) => socket.send_to(bytes, p),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            Peer::Abstract(a) => socket.send_to_addr(bytes, a),
        }
    }
    /// Whether crawl has bound it: its file is there, or a connect to the name is taken.
    fn bound(&self) -> bool {
        match self {
            Peer::Path(p) => p.exists(),
            #[cfg(any(target_os = "linux", target_os = "android"))]
            Peer::Abstract(a) => std::os::unix::net::UnixDatagram::unbound().and_then(|s| s.connect_addr(a)).is_ok(),
        }
    }
}

/// Whether crawl's channel is in the abstract namespace: on Android, whose SELinux policy
/// refuses a socket file in the shell's data folder (EACCES on the emulator) and may in an
/// app's; ISORUN_SOCKET=abstract or =fs chooses elsewhere (Linux).
#[cfg(unix)]
fn abstract_socket() -> bool {
    match std::env::var("ISORUN_SOCKET").as_deref() {
        Ok("abstract") => cfg!(any(target_os = "linux", target_os = "android")),
        Ok("fs") => false,
        _ => cfg!(target_os = "android"),
    }
}

/// An abstract socket name as crawl binds it (15-abstract-socket.patch): the whole of
/// sun_path after its leading zero, padded with zeros, since crawl's sends name the server
/// with sizeof(sockaddr_un) and so the padded name.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn abstract_addr(name: &str) -> std::io::Result<std::os::unix::net::SocketAddr> {
    #[cfg(target_os = "android")]
    use std::os::android::net::SocketAddrExt;
    #[cfg(target_os = "linux")]
    use std::os::linux::net::SocketAddrExt;
    let mut padded = [0u8; 107];
    let n = name.len().min(padded.len());
    padded[..n].copy_from_slice(&name.as_bytes()[..n]);
    std::os::unix::net::SocketAddr::from_abstract_name(padded)
}

#[cfg(unix)]
impl Socket for UnixSocket {
    fn send(&self, bytes: &[u8]) -> std::io::Result<()> {
        self.crawl.send(&self.socket, bytes).map(|_| ())
    }
    fn reader(&self) -> std::io::Result<Box<dyn FnMut(&mut [u8]) -> std::io::Result<usize> + Send>> {
        let r = self.socket.try_clone()?;
        Ok(Box::new(move |buf| r.recv(buf)))
    }
}

/// Windows has no Unix datagram sockets: crawl's webtiles channel is its stdin and stdout there
/// (13-windows-webtiles.patch), a control message a line of JSON, its output as the socket
/// carries it.
#[cfg(windows)]
struct PipeChannel {
    stdin: std::sync::Mutex<std::process::ChildStdin>,
    stdout: std::sync::Mutex<Option<std::process::ChildStdout>>,
}

#[cfg(windows)]
impl Socket for PipeChannel {
    fn send(&self, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        let mut w = self.stdin.lock().map_err(|_| std::io::Error::other("poisoned"))?;
        w.write_all(bytes)?;
        w.write_all(b"\n")?;
        w.flush()
    }
    fn reader(&self) -> std::io::Result<Box<dyn FnMut(&mut [u8]) -> std::io::Result<usize> + Send>> {
        use std::io::Read;
        let mut r = self.stdout.lock().ok().and_then(|mut o| o.take()).ok_or_else(|| std::io::Error::other("crawl's output is taken"))?;
        Ok(Box::new(move |buf| match r.read(buf)? {
            0 => Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "crawl closed its output")),
            n => Ok(n),
        }))
    }
}

struct Child_ {
    child: Child,
    /// What goes to crawl, written by its own thread ([`write_to_crawl`]).
    input: std::sync::mpsc::Sender<Vec<u8>>,
    run_dir: PathBuf,
    /// Where crawl writes its crash files (its morgue folder), and when it started: a crash
    /// file newer than that is this run's.
    morgue: PathBuf,
    started: std::time::SystemTime,
    status: Option<std::process::ExitStatus>,
    output: Receiver<Output>,
    /// The pipe kept open as crawl's stdin, which it never reads from.
    _stdin: Option<std::process::ChildStdin>,
    /// The install it runs from, kept on the disk till it is gone ([`RUNNING`]).
    engine: PathBuf,
}

impl Drop for Child_ {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.run_dir);
        if let Ok(mut r) = RUNNING.lock() {
            if let Some(at) = r.iter().position(|d| *d == self.engine) {
                r.remove(at);
            }
        }
    }
}

impl Process for Child_ {
    fn control(&mut self, json: &str) {
        // never written here, on the app's thread: see write_to_crawl
        let _ = self.input.send(json.as_bytes().to_vec());
    }

    fn poll(&mut self, out: &mut Vec<Output>) {
        while let Ok(o) = self.output.try_recv() {
            out.push(o);
        }
    }

    fn exited(&mut self) -> Option<i32> {
        match self.child.try_wait() {
            Ok(Some(status)) => {
                self.status = Some(status);
                Some(status.code().unwrap_or(-1))
            }
            Ok(None) => None,
            Err(_) => Some(-1),
        }
    }

    fn crash_report(&mut self) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        #[cfg(unix)]
        if let Some(sig) = self.status.and_then(|s| std::os::unix::process::ExitStatusExt::signal(&s)) {
            parts.push(format!("crawl was stopped by signal {sig} ({})", signal_name(sig)));
        }
        let log = std::fs::read_to_string(self.run_dir.join("crawl.log")).unwrap_or_default();
        let log = log.trim();
        if !log.is_empty() {
            // the end of it: what came last is what went wrong
            let tail: Vec<&str> = log.lines().rev().take(60).collect();
            parts.push(tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
        }
        if let Some(file) = newest_crash_file(&self.morgue, self.started) {
            if let Ok(text) = std::fs::read_to_string(&file) {
                let head: Vec<&str> = text.lines().take(80).collect();
                parts.push(format!("--- {}\n{}", file.display(), head.join("\n")));
            }
        }
        (!parts.is_empty()).then(|| parts.join("\n"))
    }

    fn hangup(&mut self) -> Hangup {
        #[cfg(unix)]
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGHUP);
        }
        // crawl on Windows takes the hangup as a control message (13-windows-webtiles.patch):
        // there are no signals to send it
        #[cfg(windows)]
        self.control(r#"{"msg":"hangup"}"#);
        Hangup::Exits
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
    }

    /// On Unix crawl has its hangup already (a signal, sent at once): it saves by itself, and
    /// the wait for it is a thread's, not the app's (Leave from a game blocked the frame for up
    /// to five seconds, an ANR on Android). Should the app end first, crawl's parent-death
    /// hangup has it save all the same. On Windows the hangup is a message on crawl's input,
    /// which the app must live to send: the wait stays here.
    fn finish(self: Box<Self>, seconds: f64) {
        let mut me = self;
        #[cfg(unix)]
        {
            let spawned = std::thread::Builder::new().name("crawl exit".into()).spawn(move || {
                me.wait_exit(seconds);
                me.retire();
            });
            if let Err(e) = spawned {
                log::warn!("no thread to wait for crawl's save: {e}");
            }
        }
        #[cfg(not(unix))]
        {
            me.wait_exit(seconds);
            me.retire();
        }
    }

    fn wait_exit(&mut self, seconds: f64) {
        let deadline = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A send that waits this long for crawl is logged: what kept crawl is the next report's clue.
const SLOW_SEND: Duration = Duration::from_millis(500);

/// Crawl's input, written on a thread of its own. Crawl reads its socket only between its
/// commands (`await_input`, and `kbhit` while it runs or rests): while it works on a turn, makes
/// a level, writes a save or sleeps in its own `delay` (a 100 ms flash for every command at low
/// health, an animation's frames), what is sent waits in its socket, which holds ten datagrams
/// (`net.unix.max_dgram_qlen`) and then blocks the sender. Written on the app's thread, a
/// player's taps in a fight blocked the frame for up to the 2 s write timeout a message, and
/// Android's input dispatch, which waits on that thread, called the app not responding after
/// five. Here the thread waits instead, as long as crawl takes, and keeps the order; it ends
/// when the game's channel is dropped, or when crawl is gone (a send refused).
fn write_to_crawl(socket: Box<dyn Socket>, rx: Receiver<Vec<u8>>) {
    while let Ok(bytes) = rx.recv() {
        let started = Instant::now();
        loop {
            match socket.send(&bytes) {
                Ok(()) => break,
                // the write timeout: crawl has not read for a while; it gets the message when it does
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => continue,
                Err(e) => {
                    log::warn!("crawl socket send: {e}");
                    if matches!(e.kind(), std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound | std::io::ErrorKind::BrokenPipe) {
                        return;
                    }
                    break;
                }
            }
        }
        let waited = started.elapsed();
        if waited >= SLOW_SEND {
            log::warn!("crawl took {} ms to read a message (it was busy: a turn, a level, a save or its own delay)", waited.as_millis());
        }
    }
}

/// The crash file crawl wrote (`crash-<name>-<time>.txt` in its morgue folder) after `since`.
fn newest_crash_file(morgue: &Path, since: std::time::SystemTime) -> Option<PathBuf> {
    std::fs::read_dir(morgue)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("crash-"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(t, _)| *t >= since)
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

#[cfg(unix)]
fn signal_name(sig: i32) -> &'static str {
    match sig {
        libc::SIGSEGV => "SIGSEGV, a bad memory access",
        libc::SIGABRT => "SIGABRT, an abort",
        libc::SIGBUS => "SIGBUS",
        libc::SIGILL => "SIGILL",
        libc::SIGFPE => "SIGFPE",
        libc::SIGSYS => "SIGSYS, a system call the system forbids",
        libc::SIGKILL => "SIGKILL",
        libc::SIGHUP => "SIGHUP",
        libc::SIGTERM => "SIGTERM",
        libc::SIGPIPE => "SIGPIPE",
        _ => "a signal",
    }
}

/// Start crawl for `user`: the process and the folder its save is kept in.
pub(super) fn launch(b: &Build, user: &str, extra: Vec<String>, rc: &str, wake: Wake) -> Result<(Box<dyn Process>, String), String> {
    let i = install_of(|build| build == b).ok_or("no offline engine")?;
    let base = crate::platform::storage::data_dir().unwrap_or_else(std::env::temp_dir);
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // short: a socket's path has room for 107 bytes
    let mut run_dir = base.join("run").join(format!("{}-{n}", std::process::id()));
    if run_dir.as_os_str().len() > 80 {
        run_dir = std::env::temp_dir().join(format!("isorun-{}-{n}", std::process::id()));
    }
    let _ = std::fs::remove_dir_all(&run_dir);
    std::fs::create_dir_all(&run_dir).map_err(|e| e.to_string())?;
    let save_dir = save_dir(&b.slot(), user);
    std::fs::create_dir_all(&save_dir).map_err(|e| e.to_string())?;
    let morgue = save_dir.join("morgue");
    // made here, so crawl finds it there: crawl makes a missing folder from the root down,
    // and an Android app may not read the folders above its own (14-android-webtiles.patch)
    let _ = std::fs::create_dir_all(&morgue);
    let crawl_sock = run_dir.join("crawl.sock");
    #[cfg(unix)]
    let (socket, peer, sock_arg) = {
        let (socket, peer, arg) = if abstract_socket() {
            #[cfg(any(target_os = "linux", target_os = "android"))]
            {
                let tag = format!("isorun-{}-{n}", std::process::id());
                let own = abstract_addr(&format!("{tag}-srv")).map_err(|e| format!("socket: {e}"))?;
                let socket = std::os::unix::net::UnixDatagram::bind_addr(&own).map_err(|e| format!("socket: {e}"))?;
                let name = format!("{tag}-crawl");
                (socket, Peer::Abstract(abstract_addr(&name).map_err(|e| format!("socket: {e}"))?), format!("@{name}"))
            }
            #[cfg(not(any(target_os = "linux", target_os = "android")))]
            unreachable!()
        } else {
            let socket =
                std::os::unix::net::UnixDatagram::bind(run_dir.join("srv.sock")).map_err(|e| format!("socket {}: {e}", run_dir.join("srv.sock").display()))?;
            (socket, Peer::Path(crawl_sock.clone()), crawl_sock.display().to_string())
        };
        let _ = socket.set_write_timeout(Some(Duration::from_secs(2)));
        (socket, peer, arg)
    };
    // on Windows the name is only a token: the channel is the pipes
    #[cfg(windows)]
    let sock_arg = "pipe".to_string();
    let mut args: Vec<String> = vec!["-headless".into(), "-name".into(), user.into(), "-webtiles-socket".into(), sock_arg, "-await-connection".into()];
    args.extend(extra);
    for opt in [format!("save_dir={}", save_dir.display()), format!("morgue_dir={}", morgue.display())] {
        args.push("-extra-opt-first".into());
        args.push(opt);
    }
    let rc_path = run_dir.join("init.txt");
    std::fs::write(&rc_path, rc).map_err(|e| e.to_string())?;
    args.push("-rc".into());
    args.push(rc_path.display().to_string());
    let log = std::fs::File::create(run_dir.join("crawl.log")).ok();
    let started = std::time::SystemTime::now();
    let mut command = Command::new(&i.crawl);
    // crawl hangs up with the app, as with a server: it saves and stops, and holds no save
    // locked for the next start
    #[cfg(any(target_os = "linux", target_os = "android"))]
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGHUP);
            Ok(())
        });
    }
    // no console window for crawl on Windows (CREATE_NO_WINDOW)
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .args(&args)
        .current_dir(&i.dir)
        // crawl's webtiles want a UTF-8 locale; C.UTF-8 is there on every glibc and bionic
        .env("LC_ALL", "C.UTF-8")
        .env("LANG", "C.UTF-8")
        // where crawl finds its dat, docs and settings when its binary is elsewhere (Android)
        .env("CRAWL_DIR", format!("{}{}", i.dir.display(), std::path::MAIN_SEPARATOR))
        .stdin(Stdio::piped())
        // the webtiles channel on Windows; nothing natively
        .stdout(if cfg!(windows) { Stdio::piped() } else { Stdio::null() })
        .stderr(log.map(Stdio::from).unwrap_or(Stdio::null()))
        .spawn()
        .map_err(|e| format!("{}: {e}", i.crawl.display()))?;
    let stdin = child.stdin.take();
    let start = Instant::now();
    // the pipes are there from the start; crawl's socket once it has bound it
    #[cfg(unix)]
    let ready = || peer.bound();
    #[cfg(windows)]
    let ready = || true;
    while !ready() {
        if start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            return Err("crawl did not open its socket".into());
        }
        if let Ok(Some(status)) = child.try_wait() {
            let log = std::fs::read_to_string(run_dir.join("crawl.log")).unwrap_or_default();
            let _ = std::fs::remove_dir_all(&run_dir);
            return Err(format!("crawl stopped ({status}): {}", log.trim()));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    #[cfg(unix)]
    let socket: Box<dyn Socket> = Box::new(UnixSocket { socket, crawl: peer });
    #[cfg(windows)]
    let (socket, stdin): (Box<dyn Socket>, Option<std::process::ChildStdin>) = {
        let input = stdin.ok_or("crawl's input")?;
        let output = child.stdout.take().ok_or("crawl's output")?;
        (Box::new(PipeChannel { stdin: std::sync::Mutex::new(input), stdout: std::sync::Mutex::new(Some(output)) }), None)
    };
    let (tx, rx) = channel();
    let mut read = socket.reader().map_err(|e| e.to_string())?;
    let (input, input_rx) = channel();
    std::thread::Builder::new().name("crawl input".into()).spawn(move || write_to_crawl(socket, input_rx)).map_err(|e| e.to_string())?;
    std::thread::Builder::new()
        .name("crawl output".into())
        .spawn(move || {
            let mut buf = vec![0u8; 1 << 20];
            loop {
                match read(&mut buf) {
                    Ok(n) => {
                        if tx.send(Output::Bytes(buf[..n].to_vec())).is_err() {
                            return;
                        }
                        wake();
                    }
                    Err(e) => {
                        let _ = tx.send(Output::Error(format!("crawl socket: {e}")));
                        wake();
                        return;
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    if let Ok(mut r) = RUNNING.lock() {
        r.push(i.dir.clone());
    }
    let process = Child_ { child, input, run_dir, morgue, started, status: None, output: rx, _stdin: stdin, engine: i.dir };
    Ok((Box::new(process), save_dir.display().to_string()))
}

#[cfg(test)]
mod tests {
    use super::{is_morgue_file, profile_owns};

    #[test]
    fn a_profiles_save_folders_are_its_own_in_every_slot() {
        assert!(profile_owns("Player", "crawl-0.34"));
        assert!(profile_owns("player", "crawl-git"));
        assert!(!profile_owns("Player", "crawl-0.34~kai"));
        assert!(profile_owns("Kai", "crawl-0.34~kai"));
        assert!(!profile_owns("Kai", "crawl-0.34"));
        assert!(!profile_owns("Kai", "crawl-0.34~kaia"));
        assert!(!profile_owns("Player", "rc"));
    }

    #[test]
    fn only_a_morgue_proper_is_a_morgue() {
        assert!(is_morgue_file("morgue-Kai-20261025-153000.txt"));
        assert!(is_morgue_file("morgue-a-b-20261025-153000.txt"));
        assert!(!is_morgue_file("morgue-Kai.txt"));
        assert!(!is_morgue_file("morgue-Kai-20261025-153000.lst"));
        assert!(!is_morgue_file("crash-Kai-20261025-153000.txt"));
    }
}
