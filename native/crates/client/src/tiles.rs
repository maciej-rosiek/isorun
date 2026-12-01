//! A server's gamedata with its atlases decoded: the renderer's tile source.

use isorun_gamedata::Gamedata;
use isorun_render::{AtlasImage, FineAtlas, TileSource};
use isorun_scene::{TileId, TileRect};
use std::collections::HashMap;
use std::sync::Arc;

pub struct LoadedGamedata {
    pub version: String,
    pub gd: Gamedata,
    pub atlases: HashMap<String, Arc<AtlasImage>>,
    /// The atlases redrawn finer that came with the gamedata (`<atlas>@2x.png`), by atlas.
    pub fine: HashMap<String, FineAtlas>,
}

impl TileSource for LoadedGamedata {
    fn tile(&self, id: TileId) -> Option<TileRect> {
        self.gd.tile(id, None)
    }
    fn atlas(&self, name: &str) -> Option<Arc<AtlasImage>> {
        self.atlases.get(name).cloned()
    }
    fn fine_atlas(&self, name: &str) -> Option<FineAtlas> {
        self.fine.get(name).cloned()
    }
}

/// A PNG's pixels, RGBA.
pub fn decode_png(bytes: &[u8]) -> Result<AtlasImage, String> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).map_err(|e| e.to_string())?.to_rgba8();
    Ok(AtlasImage { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

/// Parse the scripts and decode the atlases fetched for one version.
pub fn assemble(version: &str, files: HashMap<String, Vec<u8>>) -> Result<LoadedGamedata, String> {
    let texts: HashMap<String, String> =
        files.iter().filter(|(k, _)| k.ends_with(".js")).map(|(k, v)| (k.clone(), String::from_utf8_lossy(v).into_owned())).collect();
    let gd = isorun_gamedata::load_gamedata_from_map(&texts, version).map_err(|e| format!("{}: {}", e.path, e.message))?;
    let mut atlases = HashMap::new();
    let mut fine = HashMap::new();
    for name in isorun_gamedata::ATLASES {
        let file = format!("{name}.png");
        let Some(bytes) = files.get(&file) else { continue };
        let atlas = decode_png(bytes).map_err(|e| format!("{file}: {e}"))?;
        let fine_file = isorun_gamedata::fine_atlas_file(name);
        if let Some(fine_atlas) = files.get(&fine_file).and_then(|bytes| fine_atlas_of(&atlas, bytes, &fine_file)) {
            fine.insert(name.to_string(), fine_atlas);
        }
        atlases.insert(name.to_string(), Arc::new(atlas));
    }
    Ok(LoadedGamedata { version: version.to_string(), gd, atlases, fine })
}

/// An `@2x` atlas, when it decodes and is a whole multiple of its atlas's size; else logged and left out.
fn fine_atlas_of(atlas: &AtlasImage, bytes: &[u8], file: &str) -> Option<FineAtlas> {
    let image = decode_png(bytes).map_err(|e| log::warn!("{file}: {e}")).ok()?;
    let detail = image.width / atlas.width.max(1);
    if detail < 2 || image.width != atlas.width * detail || image.height != atlas.height * detail {
        log::warn!("{file} is {}x{}, not a multiple of the atlas's {}x{}", image.width, image.height, atlas.width, atlas.height);
        return None;
    }
    Some(FineAtlas { detail, image: Arc::new(image) })
}
