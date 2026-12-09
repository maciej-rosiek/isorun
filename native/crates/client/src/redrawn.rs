//! The redrawn sprites in a game online: a server sends crawl's atlases alone, so their `@2x`
//! atlases are made on this device from the hosted page's pack (`engine/hd/online.py`), which
//! holds every cell's redraw by a hash of the cell's own pixels. A cell the pack does not hold
//! (art newer or older than the engines', or one whose redraw is its Scale2x) is Scale2x.
//!
//! The pack's files are kept for good under their id: natively in the data folder, on the web by
//! the browser (`_headers`, the service worker).

use crate::platform::http;
use crate::tiles::LoadedGamedata;
use isorun_render::{AtlasImage, FineAtlas};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// The pack's pointer under the hosted page's origin, asked for on every load.
pub const POINTER: &str = "/hd/pack.json";

const INDEX_MAGIC: &[u8; 4] = b"IRHD";
const INDEX_VERSION: u32 = 1;
const RECORD: usize = 18;

/// Which pack the hosted page serves (`pack.json`).
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct PackInfo {
    pub id: String,
    pub sheets: usize,
}

impl PackInfo {
    pub fn parse(bytes: &[u8]) -> Result<PackInfo, String> {
        let info: PackInfo = serde_json::from_slice(bytes).map_err(|e| format!("pack.json: {e}"))?;
        if info.id.is_empty() || !info.id.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("pack.json: no pack id in {:?}", info.id));
        }
        Ok(info)
    }

    /// The pack's files: the index, then its sheets in order.
    pub fn files(&self) -> Vec<String> {
        std::iter::once("index.bin".to_string()).chain((0..self.sheets).map(|n| format!("tiles-{n}.png"))).collect()
    }

    pub fn url(&self, origin: &str, file: &str) -> String {
        format!("{}/hd/{}/{file}", origin.trim_end_matches('/'), self.id)
    }
}

/// Where one cell's redraw is: `sheet`'s `2w x 2h` at `x, y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub sheet: u16,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

/// `index.bin`: the cells' keys and where their redraws are.
pub fn parse_index(bytes: &[u8]) -> Result<HashMap<u64, Entry>, String> {
    let header = bytes.get(..12).ok_or("index.bin: too short")?;
    if &header[..4] != INDEX_MAGIC {
        return Err("index.bin: not a pack index".into());
    }
    let version = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    if version != INDEX_VERSION {
        return Err(format!("index.bin: version {version}, not {INDEX_VERSION}"));
    }
    let count = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
    let records = &bytes[12..];
    if records.len() != count * RECORD {
        return Err(format!("index.bin: {} bytes for {count} cells", records.len()));
    }
    let u16_at = |r: &[u8], at: usize| u16::from_le_bytes([r[at], r[at + 1]]);
    Ok(records
        .chunks_exact(RECORD)
        .map(|r| {
            let key = u64::from_le_bytes(r[..8].try_into().unwrap_or_default());
            (key, Entry { sheet: u16_at(r, 8), x: u16_at(r, 10), y: u16_at(r, 12), w: u16_at(r, 14), h: u16_at(r, 16) })
        })
        .collect())
}

/// A cell's key: the first 8 bytes (little-endian) of the SHA-256 of its width and height (u32,
/// little-endian) and its RGBA rows, a transparent pixel all zero (`online.py` `cell_key`).
pub fn cell_key(atlas: &AtlasImage, sx: u32, sy: u32, w: u32, h: u32) -> u64 {
    let mut hash = Sha256::new();
    hash.update(w.to_le_bytes());
    hash.update(h.to_le_bytes());
    let mut row = Vec::with_capacity(w as usize * 4);
    for y in sy..sy + h {
        let start = ((y * atlas.width + sx) * 4) as usize;
        row.clear();
        for pixel in atlas.rgba[start..start + w as usize * 4].chunks_exact(4) {
            row.extend_from_slice(if pixel[3] == 0 { &[0; 4] } else { pixel });
        }
        hash.update(&row);
    }
    let digest = hash.finalize();
    u64::from_le_bytes(digest[..8].try_into().unwrap_or_default())
}

/// A cell of `atlas` Scale2x'd into `fine` (twice its size) at twice its place.
fn scale2x_cell(atlas: &AtlasImage, fine: &mut [u8], sx: u32, sy: u32, w: u32, h: u32) {
    let pixel = |x: i64, y: i64| -> [u8; 4] {
        let x = x.clamp(sx as i64, (sx + w - 1) as i64) as u32;
        let y = y.clamp(sy as i64, (sy + h - 1) as i64) as u32;
        let at = ((y * atlas.width + x) * 4) as usize;
        [atlas.rgba[at], atlas.rgba[at + 1], atlas.rgba[at + 2], atlas.rgba[at + 3]]
    };
    let fine_width = atlas.width * 2;
    for y in sy..sy + h {
        for x in sx..sx + w {
            let (x, y) = (x as i64, y as i64);
            let centre = pixel(x, y);
            let (up, down, left, right) = (pixel(x, y - 1), pixel(x, y + 1), pixel(x - 1, y), pixel(x + 1, y));
            let keep = up != down && left != right;
            let corners = [
                if keep && left == up { up } else { centre },
                if keep && up == right { right } else { centre },
                if keep && down == left { left } else { centre },
                if keep && right == down { down } else { centre },
            ];
            for (n, colour) in corners.iter().enumerate() {
                let fx = x as u32 * 2 + (n as u32 % 2);
                let fy = y as u32 * 2 + (n as u32 / 2);
                let at = ((fy * fine_width + fx) * 4) as usize;
                fine[at..at + 4].copy_from_slice(colour);
            }
        }
    }
}

/// A redraw to copy from a sheet of the pack into an atlas being made.
struct Placement {
    atlas: usize,
    entry: Entry,
    sx: u32,
    sy: u32,
}

/// The `@2x` atlases being made, a step at a time (the web has one thread: a step a frame).
pub struct Composer {
    names: Vec<String>,
    atlases: Vec<Arc<AtlasImage>>,
    fine: Vec<Vec<u8>>,
    sheets: Vec<Option<Vec<u8>>>,
    copies: Vec<Vec<Placement>>,
    next_sheet: usize,
    pub matched: usize,
    pub drawn: usize,
}

impl Composer {
    /// Every cell of every atlas looked up in the pack (the ones it lacks drawn by Scale2x); the
    /// sheets are decoded and copied from by [`Composer::step`].
    pub fn new(gd: &LoadedGamedata, index: &[u8], sheets: Vec<Vec<u8>>) -> Result<Composer, String> {
        let index = parse_index(index)?;
        let mut composer = Composer {
            names: Vec::new(),
            atlases: Vec::new(),
            fine: Vec::new(),
            copies: (0..sheets.len()).map(|_| Vec::new()).collect(),
            sheets: sheets.into_iter().map(Some).collect(),
            next_sheet: 0,
            matched: 0,
            drawn: 0,
        };
        for module in gd.gd.modules() {
            let Some(atlas) = gd.atlases.get(module.atlas) else { continue };
            let slot = composer.names.len();
            let mut fine = vec![0u8; atlas.width as usize * atlas.height as usize * 16];
            let mut seen = HashSet::new();
            for info in module.tile_infos() {
                let (sx, sy, ex, ey) = (info.sx, info.sy, info.ex, info.ey);
                if ex <= sx || ey <= sy || sx < 0 || sy < 0 || ex as u32 > atlas.width || ey as u32 > atlas.height || !seen.insert((sx, sy, ex, ey)) {
                    continue;
                }
                let (sx, sy, w, h) = (sx as u32, sy as u32, (ex - sx) as u32, (ey - sy) as u32);
                match index.get(&cell_key(atlas, sx, sy, w, h)) {
                    Some(&entry) if (entry.w as u32, entry.h as u32) == (w, h) && (entry.sheet as usize) < composer.copies.len() => {
                        composer.copies[entry.sheet as usize].push(Placement { atlas: slot, entry, sx, sy });
                        composer.matched += 1;
                    }
                    _ => {
                        scale2x_cell(atlas, &mut fine, sx, sy, w, h);
                        composer.drawn += 1;
                    }
                }
            }
            composer.names.push(module.atlas.to_string());
            composer.atlases.push(atlas.clone());
            composer.fine.push(fine);
        }
        Ok(composer)
    }

    /// Decode one sheet of the pack and copy its redraws in; true once every sheet is in.
    pub fn step(&mut self) -> Result<bool, String> {
        let Some(bytes) = self.sheets.get_mut(self.next_sheet).and_then(Option::take) else { return Ok(true) };
        let copies = std::mem::take(&mut self.copies[self.next_sheet]);
        self.next_sheet += 1;
        if copies.is_empty() {
            return Ok(self.next_sheet >= self.sheets.len());
        }
        let sheet = crate::tiles::decode_png(&bytes).map_err(|e| format!("tiles-{}.png: {e}", self.next_sheet - 1))?;
        for copy in copies {
            let atlas = &self.atlases[copy.atlas];
            let fine_width = atlas.width as usize * 2;
            let (w, h) = (copy.entry.w as usize * 2, copy.entry.h as usize * 2);
            let (x, y) = (copy.entry.x as usize, copy.entry.y as usize);
            if x + w > sheet.width as usize || y + h > sheet.height as usize {
                continue;
            }
            let fine = &mut self.fine[copy.atlas];
            for row in 0..h {
                let from = ((y + row) * sheet.width as usize + x) * 4;
                let to = ((copy.sy as usize * 2 + row) * fine_width + copy.sx as usize * 2) * 4;
                fine[to..to + w * 4].copy_from_slice(&sheet.rgba[from..from + w * 4]);
            }
        }
        Ok(self.next_sheet >= self.sheets.len())
    }

    /// The `@2x` atlases, by atlas.
    pub fn finish(self) -> HashMap<String, FineAtlas> {
        self.names
            .into_iter()
            .zip(self.atlases)
            .zip(self.fine)
            .map(|((name, atlas), rgba)| {
                let image = AtlasImage { width: atlas.width * 2, height: atlas.height * 2, rgba };
                (name, FineAtlas { detail: 2, image: Arc::new(image) })
            })
            .collect()
    }
}

/// Where the pack's files are kept natively: `<data>/hd/<id>/<file>`.
#[cfg(not(target_arch = "wasm32"))]
fn kept_path(info: &PackInfo, file: &str) -> Option<std::path::PathBuf> {
    Some(crate::platform::storage::data_dir()?.join("hd").join(&info.id).join(file))
}

#[cfg(not(target_arch = "wasm32"))]
fn kept(info: &PackInfo, file: &str) -> Option<Vec<u8>> {
    std::fs::read(kept_path(info, file)?).ok()
}

#[cfg(target_arch = "wasm32")]
fn kept(_info: &PackInfo, _file: &str) -> Option<Vec<u8>> {
    None
}

/// Keep a fetched file of the pack, and drop the packs of other ids.
#[cfg(not(target_arch = "wasm32"))]
fn keep(info: &PackInfo, file: &str, bytes: &[u8]) {
    let Some(path) = kept_path(info, file) else { return };
    let Some(folder) = path.parent() else { return };
    if let Some(packs) = folder.parent().and_then(|p| std::fs::read_dir(p).ok()) {
        for other in packs.flatten().filter(|e| e.file_name() != info.id.as_str()) {
            let _ = std::fs::remove_dir_all(other.path());
        }
    }
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::write(path, bytes);
}

#[cfg(target_arch = "wasm32")]
fn keep(_info: &PackInfo, _file: &str, _bytes: &[u8]) {}

type Done = Arc<Mutex<Option<Result<HashMap<String, FineAtlas>, String>>>>;

enum Stage {
    Pointer(http::Request),
    Files {
        info: PackInfo,
        requests: Vec<(String, Option<http::Request>)>,
        files: HashMap<String, Vec<u8>>,
    },
    #[cfg(target_arch = "wasm32")]
    Composing(Box<Composer>),
    Threaded(Done),
}

/// A pack on its way to `@2x` atlases for one version's gamedata.
pub struct RedrawnLoad {
    pub version: String,
    origin: String,
    gamedata: Arc<LoadedGamedata>,
    stage: Option<Stage>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl RedrawnLoad {
    pub fn start(origin: String, gamedata: Arc<LoadedGamedata>, wake: Arc<dyn Fn() + Send + Sync>) -> RedrawnLoad {
        let w = wake.clone();
        let pointer = http::get(&format!("{}{POINTER}", origin.trim_end_matches('/')), move || w());
        RedrawnLoad { version: gamedata.version.clone(), origin, gamedata, stage: Some(Stage::Pointer(pointer)), wake }
    }

    /// Move on; the `@2x` atlases once they are made, or why there are none.
    pub fn progress(&mut self) -> Option<Result<HashMap<String, FineAtlas>, String>> {
        let stage = self.stage.take()?;
        let next = match stage {
            Stage::Pointer(request) => match request.take() {
                None => Stage::Pointer(request),
                Some(Err(e)) => return Some(Err(format!("pack.json: {e}"))),
                Some(Ok(bytes)) => {
                    let info = match PackInfo::parse(&bytes) {
                        Ok(info) => info,
                        Err(e) => return Some(Err(e)),
                    };
                    let mut files = HashMap::new();
                    let mut requests = Vec::new();
                    for file in info.files() {
                        if let Some(bytes) = kept(&info, &file) {
                            files.insert(file, bytes);
                        } else {
                            let w = self.wake.clone();
                            let request = http::get(&info.url(&self.origin, &file), move || w());
                            requests.push((file, Some(request)));
                        }
                    }
                    (self.wake)();
                    Stage::Files { info, requests, files }
                }
            },
            Stage::Files { info, mut requests, mut files } => {
                for (file, request) in requests.iter_mut() {
                    match request.as_ref().and_then(http::Request::take) {
                        None => {}
                        Some(Err(e)) => return Some(Err(format!("{file}: {e}"))),
                        Some(Ok(bytes)) => {
                            keep(&info, file, &bytes);
                            files.insert(file.clone(), bytes);
                            *request = None;
                        }
                    }
                }
                requests.retain(|(_, request)| request.is_some());
                if !requests.is_empty() {
                    Stage::Files { info, requests, files }
                } else {
                    let index = files.remove("index.bin").unwrap_or_default();
                    let sheets: Vec<Vec<u8>> = (0..info.sheets).map(|n| files.remove(&format!("tiles-{n}.png")).unwrap_or_default()).collect();
                    self.compose(index, sheets)
                }
            }
            #[cfg(target_arch = "wasm32")]
            Stage::Composing(mut composer) => match composer.step() {
                Err(e) => return Some(Err(e)),
                Ok(true) => return Some(Ok(composer.finish())),
                Ok(false) => {
                    (self.wake)();
                    Stage::Composing(composer)
                }
            },
            Stage::Threaded(done) => {
                let result = done.lock().ok().and_then(|mut d| d.take());
                match result {
                    Some(result) => return Some(result),
                    None => Stage::Threaded(done),
                }
            }
        };
        self.stage = Some(next);
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn compose(&self, index: Vec<u8>, sheets: Vec<Vec<u8>>) -> Stage {
        let done: Done = Arc::new(Mutex::new(None));
        let slot = done.clone();
        let gamedata = self.gamedata.clone();
        let wake = self.wake.clone();
        let _ = std::thread::Builder::new().name("redrawn".into()).spawn(move || {
            let result = Composer::new(&gamedata, &index, sheets).and_then(|mut composer| {
                while !composer.step()? {}
                Ok(composer.finish())
            });
            if let Ok(mut d) = slot.lock() {
                *d = Some(result);
            }
            wake();
        });
        Stage::Threaded(done)
    }

    #[cfg(target_arch = "wasm32")]
    fn compose(&self, index: Vec<u8>, sheets: Vec<Vec<u8>>) -> Stage {
        let done: Done = Arc::new(Mutex::new(None));
        match Composer::new(&self.gamedata, &index, sheets) {
            Ok(composer) => {
                (self.wake)();
                Stage::Composing(Box::new(composer))
            }
            Err(e) => {
                if let Ok(mut d) = done.lock() {
                    *d = Some(Err(e));
                }
                Stage::Threaded(done)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atlas(width: u32, height: u32, pixels: &[[u8; 4]]) -> AtlasImage {
        AtlasImage { width, height, rgba: pixels.iter().flatten().copied().collect() }
    }

    #[test]
    fn a_cell_key_ignores_the_colour_under_full_transparency() {
        // given
        let a = atlas(2, 1, &[[10, 20, 30, 255], [1, 2, 3, 0]]);
        let b = atlas(2, 1, &[[10, 20, 30, 255], [9, 9, 9, 0]]);

        // when
        let (key_a, key_b) = (cell_key(&a, 0, 0, 2, 1), cell_key(&b, 0, 0, 2, 1));

        // then
        assert_eq!(key_a, key_b);
    }

    #[test]
    fn a_cell_key_is_online_py_s() {
        // given: online.py's cell_key of [[10, 20, 30, 255], [0, 0, 0, 0]], 2 wide and 1 high
        let a = atlas(2, 1, &[[10, 20, 30, 255], [5, 5, 5, 0]]);

        // when
        let key = cell_key(&a, 0, 0, 2, 1);

        // then
        assert_eq!(key, 0xa925_c6da_0dd8_9bec);
    }

    #[test]
    fn the_index_reads_back_its_records() {
        // given
        let mut bytes = b"IRHD".to_vec();
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(42u64.to_le_bytes());
        for v in [1u16, 64, 128, 32, 16] {
            bytes.extend(v.to_le_bytes());
        }

        // when
        let index = parse_index(&bytes).unwrap();

        // then
        assert_eq!(index.get(&42), Some(&Entry { sheet: 1, x: 64, y: 128, w: 32, h: 16 }));
    }

    #[test]
    fn a_short_index_is_refused() {
        assert!(parse_index(b"IRHD\x01\0\0\0\x02\0\0\0").is_err());
    }

    #[test]
    fn scale2x_of_a_flat_cell_doubles_it() {
        // given
        let a = atlas(1, 1, &[[7, 8, 9, 255]]);
        let mut fine = vec![0u8; 16];

        // when
        scale2x_cell(&a, &mut fine, 0, 0, 1, 1);

        // then
        assert_eq!(fine, [7, 8, 9, 255].repeat(4));
    }

    #[test]
    fn the_pointer_names_its_files() {
        // given
        let info = PackInfo::parse(br#"{"id": "4f6f26c2caaddbc3", "sheets": 2, "tiles": 9010}"#).unwrap();

        // when
        let files = info.files();

        // then
        assert_eq!(files, ["index.bin", "tiles-0.png", "tiles-1.png"]);
        assert_eq!(info.url("https://a.b/", "index.bin"), "https://a.b/hd/4f6f26c2caaddbc3/index.bin");
    }
}
