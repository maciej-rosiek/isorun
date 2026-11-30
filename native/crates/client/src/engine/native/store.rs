//! The engines a desktop downloads: each channel's builds as `.github/workflows/isorun-engine-native.yml`
//! publishes them, on the rolling prereleases `engine-stable` and `engine-trunk`: a pointer a
//! target (`engine-linux-x86_64.json`, `engine-windows-x64.json`, written by
//! `engine/pack-native.mjs`) beside the archive it names, an engine folder as `engine/native.sh`
//! stages it, packed as a `.tar.gz`.
//!
//! On the disk a channel is `<data>/engines/<channel>/`: a folder a build (`<build>/`, the
//! archive unpacked) and `current`, the name of the one its games play. A download goes to
//! `.<build>.part` and is unpacked into `.<build>.unpack/`, which is renamed into place only once
//! it is whole and checked, and `current` is replaced the same way, so an interrupted download
//! leaves the channel as it was.

use super::{read_install, Install};
use crate::engine::Build;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the releases are: `<base>/engine-<channel>/<file>`. `ISORUN_ENGINE_RELEASES` names
/// another (a local server, in a test).
const RELEASES: &str = "https://github.com/maciej-rosiek/isorun/releases/download";

/// The builds published for this machine: none where no engine is built for it (Android, which
/// runs only the crawl its APK ships; macOS; ARM).
pub fn target() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x86_64")
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some("windows-x64")
    } else {
        None
    }
}

/// A channel's newest build for one target, as its release names it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Pointer {
    pub channel: String,
    /// The build: crawl's commit (short) and the recipe, so a change of the patches is a new build
    /// of the same commit.
    pub build: String,
    /// crawl's own version string, `0.34.1-4-g0e95e087e2`.
    pub version: String,
    pub commit: String,
    #[serde(default)]
    pub gamedata: String,
    /// The archive's file name in the same release.
    pub archive: String,
    pub size: u64,
    pub sha256: String,
}

impl Pointer {
    pub fn to_build(&self) -> Build {
        let version = if self.gamedata.is_empty() { self.commit.clone() } else { self.gamedata.clone() };
        Build { channel: self.channel.clone(), version, crawl_version: self.version.clone() }
    }

    /// Whether this build is one to download over `installed`: another build of a crawl no older
    /// (a newer commit, or the same one with other patches). The engine a package ships names no
    /// build, only its commit: a published build of that commit is no update to it.
    pub fn updates(&self, installed: &Install) -> bool {
        if self.commit == installed.build.version {
            return installed.id != installed.build.version && self.build != installed.id;
        }
        version_key(&self.version) >= version_key(&installed.build.crawl_version)
    }
}

/// crawl's version as numbers to compare within a channel: `0.34.1-4-g0e95e087e2` is
/// `[0, 34, 1, 4]` (the release, then the commits since its tag), `0.35-a0-1234-gabc` is
/// `[0, 35, 0, 1234]`.
pub fn version_key(version: &str) -> Vec<u64> {
    let described = version.rsplit_once("-g").map_or(version, |(v, _)| v);
    described.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).filter_map(|n| n.parse().ok()).collect()
}

/// Which of two installs of a channel its games play: the downloaded one unless the engine the
/// app came with is newer (a newer package after an old download).
pub fn newest(bundled: Option<Install>, downloaded: Option<Install>) -> Option<Install> {
    match (bundled, downloaded) {
        (Some(b), Some(d)) => Some(if version_key(&d.build.crawl_version) >= version_key(&b.build.crawl_version) { d } else { b }),
        (b, d) => d.or(b),
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    /// `<data>/engines`.
    pub root: PathBuf,
    pub base: String,
    pub target: String,
}

impl Store {
    /// The app's store: in its data folder, for this machine's target.
    pub fn of_app() -> Option<Store> {
        let target = target()?;
        let root = crate::platform::storage::data_dir()?.join("engines");
        let base = std::env::var("ISORUN_ENGINE_RELEASES").ok().filter(|b| !b.is_empty()).unwrap_or_else(|| RELEASES.into());
        Some(Store { root, base, target: target.into() })
    }

    fn url(&self, channel: &str, file: &str) -> String {
        format!("{}/engine-{channel}/{file}", self.base.trim_end_matches('/'))
    }

    fn channel_dir(&self, channel: &str) -> PathBuf {
        self.root.join(channel)
    }

    /// What is published of `channel` for this target; none when nothing is (yet).
    pub fn fetch_pointer(&self, channel: &str) -> Result<Option<Pointer>, String> {
        let url = self.url(channel, &format!("engine-{}.json", self.target));
        let agent = agent(Some(Duration::from_secs(30)));
        let mut response = match agent.get(&url).call() {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            Err(e) => return Err(reach_error(&url, e)),
        };
        let body = response.body_mut().with_config().limit(1 << 20).read_to_vec().map_err(|e| reach_error(&url, e))?;
        let pointer: Pointer = serde_json::from_slice(&body).map_err(|e| format!("what is published of {channel} does not read ({e})"))?;
        Ok((pointer.channel == channel).then_some(pointer))
    }

    /// The build `channel` plays from its downloads, if it has one.
    pub fn current(&self, channel: &str) -> Option<Install> {
        let dir = self.channel_dir(channel);
        let name = std::fs::read_to_string(dir.join("current")).ok()?;
        let name = name.trim();
        (!name.is_empty() && !name.starts_with('.')).then(|| read_install(&dir.join(name))).flatten()
    }

    /// Download `pointer`'s archive, check it, unpack it and make it the channel's build.
    /// `progress` hears the percent each time it moves.
    pub fn install(&self, pointer: &Pointer, progress: &mut dyn FnMut(u8)) -> Result<Install, String> {
        if pointer.build.is_empty() || pointer.build.contains(['/', '\\', '.']) || pointer.archive.contains(['/', '\\']) {
            return Err(format!("a build named {:?} is not one to install", pointer.build));
        }
        let dir = self.channel_dir(&pointer.channel);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let part = dir.join(format!(".{}.part", pointer.build));
        let unpack = dir.join(format!(".{}.unpack", pointer.build));
        let result = self.download(pointer, &part, progress).and_then(|()| unpack_into(&part, &unpack)).and_then(|()| place(pointer, &dir, &unpack));
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_dir_all(&unpack);
        result
    }

    fn download(&self, pointer: &Pointer, part: &Path, progress: &mut dyn FnMut(u8)) -> Result<(), String> {
        let url = self.url(&pointer.channel, &pointer.archive);
        // no limit on the whole: a big archive on a slow line takes its time
        let agent = agent(None);
        let mut response = agent.get(&url).call().map_err(|e| reach_error(&url, e))?;
        let mut reader = response.body_mut().with_config().limit(pointer.size + 1).reader();
        let mut file = std::fs::File::create(part).map_err(|e| format!("{}: {e}", part.display()))?;
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 1 << 16];
        let mut got: u64 = 0;
        let mut told = None;
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("the download broke off ({e})"))?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| format!("{}: {e}", part.display()))?;
            got += n as u64;
            let percent = (got * 100 / pointer.size.max(1)).min(99) as u8;
            if told != Some(percent) {
                told = Some(percent);
                progress(percent);
            }
        }
        file.sync_all().map_err(|e| format!("{}: {e}", part.display()))?;
        if got != pointer.size {
            return Err(format!("the download came to {got} bytes, not {}", pointer.size));
        }
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !sum.eq_ignore_ascii_case(&pointer.sha256) {
            return Err("the download was damaged (its checksum differs)".into());
        }
        progress(100);
        Ok(())
    }

    /// Remove `channel`'s builds but its current one and those `keep` holds (a game runs from
    /// it), and what an interrupted download left. A folder that will not go (Windows keeps a
    /// running crawl.exe) goes next time.
    pub fn sweep(&self, channel: &str, keep: &dyn Fn(&Path) -> bool) {
        let Some(current) = self.current(channel) else { return };
        let Ok(entries) = std::fs::read_dir(self.channel_dir(channel)) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|x| x == "part") {
                let _ = std::fs::remove_file(&path);
            }
            if !path.is_dir() || path == current.dir || keep(&path) {
                continue;
            }
            if let Err(e) = std::fs::remove_dir_all(&path) {
                log::warn!("an old engine stays for now: {}: {e}", path.display());
            }
        }
    }
}

fn agent(whole: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(whole)
        .build()
        .into()
}

/// A failed request in the player's words: no connection, or what the releases answered. The
/// whole of it goes to the log.
fn reach_error(url: &str, e: ureq::Error) -> String {
    log::warn!("engine releases: {url}: {e}");
    match e {
        ureq::Error::StatusCode(code) => format!("the releases answered HTTP {code}"),
        _ => "no connection".into(),
    }
}

fn unpack_into(archive: &Path, dir: &Path) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = std::fs::File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    // unpack keeps every entry inside `dir`, whatever its path says
    tar::Archive::new(flate2::read::GzDecoder::new(std::io::BufReader::new(file))).unpack(dir).map_err(|e| format!("the download did not unpack ({e})"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let crawl = dir.join("crawl");
        if crawl.exists() {
            std::fs::set_permissions(&crawl, std::fs::Permissions::from_mode(0o755)).map_err(|e| format!("{}: {e}", crawl.display()))?;
        }
    }
    Ok(())
}

/// The unpacked build into its place as the channel's current one.
fn place(pointer: &Pointer, dir: &Path, unpacked: &Path) -> Result<Install, String> {
    let wanted = pointer.to_build().version;
    match read_install(unpacked) {
        Some(i) if i.build.version == wanted => {}
        _ => return Err("the download is not an engine for this build".into()),
    }
    let target = dir.join(&pointer.build);
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    }
    std::fs::rename(unpacked, &target).map_err(|e| format!("{}: {e}", target.display()))?;
    let current = dir.join("current");
    let next = dir.join(".current");
    std::fs::write(&next, &pointer.build).map_err(|e| format!("{}: {e}", next.display()))?;
    std::fs::rename(&next, &current).map_err(|e| format!("{}: {e}", current.display()))?;
    read_install(&target).ok_or_else(|| format!("{} is not an engine", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// An HTTP server on loopback that answers GETs from its files (404 for the rest), as the
    /// releases do.
    struct Server {
        base: String,
        files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    }

    impl Server {
        fn start() -> Server {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let files: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
            let served = files.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head);
                    let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let body = served.lock().unwrap().get(&path).cloned();
                    let reply = match &body {
                        Some(b) => format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()),
                        None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
                    };
                    let _ = stream.write_all(reply.as_bytes());
                    let _ = stream.write_all(body.as_deref().unwrap_or_default());
                }
            });
            Server { base, files }
        }

        fn put(&self, path: &str, body: Vec<u8>) {
            self.files.lock().unwrap().insert(path.into(), body);
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("isorun-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// An engine folder packed as the workflow packs it: engine.json, crawl, the gamedata.
    fn archive(channel: &str, build: &str, version: &str) -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        let mut add = |path: &str, mode: u32, body: &[u8]| {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(mode);
            header.set_cksum();
            tar.append_data(&mut header, path, body).unwrap();
        };
        let info = serde_json::json!({ "version": version, "commit": COMMIT, "gamedata": COMMIT, "channel": channel, "build": build });
        add("./engine.json", 0o644, info.to_string().as_bytes());
        add(if cfg!(windows) { "./crawl.exe" } else { "./crawl" }, 0o755, b"#!/bin/sh\n");
        add(&format!("./gamedata/{COMMIT}/game.js"), 0o644, b"// the client");
        tar.into_inner().unwrap().finish().unwrap()
    }

    fn publish(server: &Server, channel: &str, build: &str, version: &str) -> Pointer {
        let bytes = archive(channel, build, version);
        let name = format!("crawl-{channel}-linux-x86_64-{build}.tar.gz");
        let sum: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        let pointer = serde_json::json!({
            "channel": channel, "build": build, "version": version, "commit": COMMIT, "gamedata": COMMIT,
            "target": "linux-x86_64", "archive": name, "size": bytes.len(), "sha256": sum,
        });
        server.put(&format!("/engine-{channel}/{name}"), bytes);
        server.put(&format!("/engine-{channel}/engine-linux-x86_64.json"), pointer.to_string().into_bytes());
        serde_json::from_value(pointer).unwrap()
    }

    fn store(server: &Server, root: &Path) -> Store {
        Store { root: root.join("engines"), base: format!("{}/", server.base), target: "linux-x86_64".into() }
    }

    #[test]
    fn versions_compare_by_release_then_commits_since_it() {
        assert_eq!(version_key("0.34.1-4-g0e95e087e2"), [0, 34, 1, 4]);
        assert_eq!(version_key("0.35-a0-1234-gabc"), [0, 35, 0, 1234]);
        assert_eq!(version_key("0.35-b1-41-g69f99e9694"), [0, 35, 1, 41]);
        assert!(version_key("0.34.0-120-gaaa") < version_key("0.34.1-4-gbbb"));
        assert!(version_key("0.35-a0-99-gaaa") < version_key("0.35-a0-100-gbbb"));
        assert!(version_key("0.34.1") < version_key("0.34.1-4-gccc"));
    }

    #[test]
    fn a_pointer_reads_and_names_its_build() {
        let text = r#"{"channel":"trunk","build":"0123456789ab-feedfacecafebeef","version":"0.35-a0-1-g0123456789","commit":"0123456789abcdef0123456789abcdef01234567","gamedata":"0123456789abcdef0123456789abcdef01234567","target":"linux-x86_64","archive":"crawl-trunk.tar.gz","size":12,"sha256":"ab","date":"2026-11-30"}"#;
        let p: Pointer = serde_json::from_str(text).unwrap();
        assert_eq!(p.to_build(), Build { channel: "trunk".into(), version: COMMIT.into(), crawl_version: "0.35-a0-1-g0123456789".into() });
        assert_eq!(p.to_build().game_id(), "offline-trunk");
    }

    #[test]
    fn an_update_is_another_build_of_a_crawl_no_older() {
        let root = scratch("updates");
        let server = Server::start();
        let s = store(&server, &root);
        let first = publish(&server, "trunk", "0123456789ab-recipe1", "0.35-a0-10-g0123456789");
        let installed = s.install(&first, &mut |_| {}).unwrap();
        assert!(!first.updates(&installed));
        let mut other_patches = first.clone();
        other_patches.build = "0123456789ab-recipe2".into();
        assert!(other_patches.updates(&installed));
        let mut newer = first.clone();
        newer.commit = "fedcba9876543210fedcba9876543210fedcba98".into();
        newer.version = "0.35-a0-11-gfedcba9876".into();
        assert!(newer.updates(&installed));
        let mut older = newer.clone();
        older.version = "0.35-a0-9-gfedcba9876".into();
        assert!(!older.updates(&installed));
        // a package's engine names only its commit: that commit published is no update to it
        let mut bundled = installed.clone();
        bundled.id = COMMIT.into();
        assert!(!first.updates(&bundled));
        assert!(newer.updates(&bundled));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_published_build_downloads_unpacks_and_becomes_the_channels() {
        let root = scratch("install");
        let server = Server::start();
        let s = store(&server, &root);
        assert_eq!(s.fetch_pointer("trunk").unwrap(), None);
        assert!(s.current("trunk").is_none());
        let published = publish(&server, "trunk", "0123456789ab-recipe1", "0.35-a0-10-g0123456789");
        let pointer = s.fetch_pointer("trunk").unwrap().unwrap();
        assert_eq!(pointer, published);
        let mut seen = Vec::new();
        let first = s.install(&pointer, &mut |p| seen.push(p)).unwrap();
        assert_eq!(seen.last(), Some(&100));
        assert!(seen.windows(2).all(|w| w[0] < w[1]), "{seen:?}");
        assert_eq!(first.id, "0123456789ab-recipe1");
        assert_eq!(first.build, pointer.to_build());
        assert_eq!(first.dir, root.join("engines/trunk/0123456789ab-recipe1"));
        assert!(first.gamedata.join("game.js").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&first.crawl).unwrap().permissions().mode() & 0o111, 0o111);
        }
        assert_eq!(s.current("trunk").map(|i| i.id), Some(first.id.clone()));

        // the next build replaces it; the old one stays while a game runs from it, then goes
        publish(&server, "trunk", "0123456789ab-recipe2", "0.35-a0-10-g0123456789");
        let second = s.install(&s.fetch_pointer("trunk").unwrap().unwrap(), &mut |_| {}).unwrap();
        assert_eq!(s.current("trunk").map(|i| i.id), Some(second.id.clone()));
        s.sweep("trunk", &|p| p == first.dir);
        assert!(first.dir.exists());
        s.sweep("trunk", &|_| false);
        assert!(!first.dir.exists());
        assert!(second.dir.exists());
        let left: Vec<String> =
            std::fs::read_dir(root.join("engines/trunk")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), 2, "{left:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_damaged_download_leaves_the_channel_as_it_was() {
        let root = scratch("damaged");
        let server = Server::start();
        let s = store(&server, &root);
        let good = publish(&server, "stable", "0123456789ab-recipe1", "0.34.1-4-g0123456789");
        let installed = s.install(&good, &mut |_| {}).unwrap();
        let mut bad = publish(&server, "stable", "0123456789ab-recipe2", "0.34.1-4-g0123456789");
        bad.sha256 = "00".repeat(32);
        assert_eq!(s.install(&bad, &mut |_| {}).unwrap_err(), "the download was damaged (its checksum differs)");
        let mut short = bad.clone();
        short.sha256 = good.sha256.clone();
        short.size += 10;
        assert!(s.install(&short, &mut |_| {}).unwrap_err().contains("bytes"));
        assert_eq!(s.current("stable").map(|i| i.id), Some(installed.id));
        let left: Vec<String> =
            std::fs::read_dir(root.join("engines/stable")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), 2, "only the build and current: {left:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_connection_is_an_error_not_a_missing_build() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let s = Store { root: scratch("offline"), base, target: "linux-x86_64".into() };
        assert_eq!(s.fetch_pointer("trunk").unwrap_err(), "no connection");
    }

    #[test]
    fn the_newer_of_the_packaged_and_the_downloaded_engine_plays() {
        let install = |id: &str, v: &str| Install {
            dir: PathBuf::from(id),
            crawl: PathBuf::new(),
            gamedata: PathBuf::new(),
            id: id.into(),
            build: Build { channel: "stable".into(), version: id.into(), crawl_version: v.into() },
        };
        let pick = |b: Option<Install>, d: Option<Install>| newest(b, d).map(|i| i.id);
        assert_eq!(pick(Some(install("b", "0.34.1-4-g1")), Some(install("d", "0.34.1-9-g2"))).as_deref(), Some("d"));
        assert_eq!(pick(Some(install("b", "0.35.0-1-g1")), Some(install("d", "0.34.1-9-g2"))).as_deref(), Some("b"));
        assert_eq!(pick(None, Some(install("d", "0.34.1-9-g2"))).as_deref(), Some("d"));
        assert_eq!(pick(Some(install("b", "0.34.1-4-g1")), None).as_deref(), Some("b"));
    }
}
