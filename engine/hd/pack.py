"""Packs the redrawn tiles (tiles/<rltiles path>.png, twice as fine) into the atlases of one
crawl version: <atlas>@2x.png beside its <atlas>.png, the same layout with every coordinate
doubled, which the client draws from where it finds them (isorun_gamedata::fine_atlas_files).

    python3 engine/hd/pack.py <crawl-ref/source/rltiles> <gamedata folder>

A cell of an atlas is matched to its source tile by its pixels. A cell no tile has exactly (a
recoloured variant crawl makes at build time) takes the redraw of the tile with the same outline
and pattern of light and dark, its colours pulled to the cell's; any other cell is Scale2x.
Needs numpy, Pillow and scipy."""

import hashlib
import json
import pathlib
import re
import sys

import numpy as np
from PIL import Image
from scipy import ndimage

TILES = pathlib.Path(__file__).resolve().parent / "tiles"
ATLASES = ["floor", "wall", "feat", "main", "player", "gui", "icons"]
MIN_SHAPE_OVERLAP = 0.9
MIN_PATTERN_CORRELATION = 0.85
tile_pattern = re.compile(r"\{w: (\d+), h: (\d+), ox: (-?\d+), oy: (-?\d+), sx: (\d+), sy: (\d+), ex: (\d+), ey: (\d+)\}")


def srgb_to_linear(values):
    values = values / 255.0
    return np.where(values <= 0.04045, values / 12.92, ((values + 0.055) / 1.055) ** 2.4)


def linear_to_srgb(values):
    values = np.clip(values, 0, 1)
    return np.where(values <= 0.0031308, values * 12.92, 1.055 * values ** (1 / 2.4) - 0.055) * 255.0


def linear_to_oklab(rgb):
    lms = rgb @ np.array([[0.4122214708, 0.2119034982, 0.0883024619], [0.5363325363, 0.6806995451, 0.2817188376], [0.0514459929, 0.1073969566, 0.6299787005]])
    lms = np.cbrt(lms)
    return lms @ np.array([[0.2104542553, 1.9779984951, 0.0259040371], [0.7936177850, -2.4285922050, 0.7827717662], [-0.0040720468, 0.4505937099, -0.8086757660]])


def oklab_to_linear(lab):
    lms = lab @ np.array([[1.0, 1.0, 1.0], [0.3963377774, -0.1055613458, -0.0894841775], [0.2158037573, -0.0638541728, -1.2914855480]])
    lms = lms ** 3
    return lms @ np.array([[4.0767416621, -1.2684380046, -0.0041960863], [-3.3077115913, 2.6097574011, -0.7034186147], [0.2309699292, -0.3413193965, 1.7076127010]])


def masked_blur(values, mask, sigma):
    weights = ndimage.gaussian_filter(mask.astype(np.float64), sigma)
    blurred = np.stack([ndimage.gaussian_filter(values[..., channel] * mask, sigma) for channel in range(values.shape[-1])], axis=-1)
    return blurred / np.maximum(weights, 1e-6)[..., None], weights


def recolour(redraw, original, chroma_sigma=1.2, lightness_sigma=2.5):
    """The redraw with its hue, saturation and lightness pulled smoothly to the original's."""
    redraw_pixels = redraw.astype(np.float64)
    original_pixels = original.astype(np.float64)
    height, width = original_pixels.shape[:2]
    redraw_lab = linear_to_oklab(srgb_to_linear(redraw_pixels[..., :3]))
    redraw_alpha = redraw_pixels[..., 3] / 255.0
    cells = redraw_lab.reshape(height, 2, width, 2, 3)
    cell_alpha = redraw_alpha.reshape(height, 2, width, 2)
    coverage = cell_alpha.mean(axis=(1, 3))
    redraw_small = (cells * cell_alpha[..., None]).sum(axis=(1, 3)) / np.maximum(cell_alpha.sum(axis=(1, 3)), 1e-6)[..., None]
    original_lab = linear_to_oklab(srgb_to_linear(original_pixels[..., :3]))
    both = (original_pixels[..., 3] >= 128) & (coverage >= 0.5)
    difference = np.where(both[..., None], original_lab - redraw_small, 0)
    chroma, weights = masked_blur(difference[..., 1:], both, chroma_sigma)
    lightness, lightness_weights = masked_blur(difference[..., :1], both, lightness_sigma)
    correction = np.concatenate([lightness * np.clip(lightness_weights / 0.2, 0, 1)[..., None], chroma * np.clip(weights / 0.2, 0, 1)[..., None]], axis=-1)
    upscaled = np.stack([ndimage.zoom(correction[..., channel], 2, order=1, mode="nearest") for channel in range(3)], axis=-1)
    fixed = linear_to_srgb(oklab_to_linear(redraw_lab + upscaled))
    return np.dstack([fixed, redraw_pixels[..., 3]]).astype(np.uint8)


def scale2x(pixels):
    padded = np.pad(pixels, ((1, 1), (1, 1), (0, 0)), mode="edge")
    centre = padded[1:-1, 1:-1]
    up, down, left, right = padded[:-2, 1:-1], padded[2:, 1:-1], padded[1:-1, :-2], padded[1:-1, 2:]

    def same(a, b):
        return (a == b).all(axis=-1)

    keep = ~same(up, down) & ~same(left, right)
    height, width = centre.shape[:2]
    result = np.zeros((height * 2, width * 2, 4), dtype=np.uint8)
    result[0::2, 0::2] = np.where((keep & same(left, up))[..., None], up, centre)
    result[0::2, 1::2] = np.where((keep & same(up, right))[..., None], right, centre)
    result[1::2, 0::2] = np.where((keep & same(down, left))[..., None], left, centre)
    result[1::2, 1::2] = np.where((keep & same(right, down))[..., None], down, centre)
    return result


def pixel_key(pixels):
    cleared = pixels.copy()
    cleared[cleared[..., 3] == 0] = 0
    return hashlib.sha1(np.ascontiguousarray(cleared).tobytes() + str(cleared.shape).encode()).hexdigest()


def trimmed(pixels):
    rows, columns = np.nonzero(pixels[..., 3])
    if not len(rows):
        return None
    return pixels[rows.min():rows.max() + 1, columns.min():columns.max() + 1], columns.min(), rows.min()


def brightness(pixels):
    solid = pixels[..., 3] >= 128
    return np.where(solid, pixels[..., :3].astype(np.float32) @ np.array([0.299, 0.587, 0.114], dtype=np.float32), 0.0), solid


def index_sources(rltiles):
    sources, shapes = {}, {}
    for path in sorted(TILES.rglob("*.png")):
        tile_id = str(path.relative_to(TILES).with_suffix(""))
        original = rltiles / f"{tile_id}.png"
        if not original.exists():
            continue
        found = trimmed(np.asarray(Image.open(original).convert("RGBA")))
        if found:
            content, left, top = found
            sources.setdefault(pixel_key(content), (tile_id, left, top))
            light, solid = brightness(content)
            shapes.setdefault(content.shape[:2], []).append(((tile_id, left, top), light.ravel(), solid.ravel()))
    return sources, {shape: (
        [entry[0] for entry in entries],
        np.stack([entry[1] for entry in entries]),
        np.stack([entry[2] for entry in entries]),
    ) for shape, entries in shapes.items()}


def closest_base(crop, shapes):
    if crop.shape[:2] not in shapes:
        return None
    names, lights, solids = shapes[crop.shape[:2]]
    light, solid = brightness(crop)
    light, solid = light.ravel(), solid.ravel()
    overlap = (solids & solid).sum(axis=1) / np.maximum((solids | solid).sum(axis=1), 1)
    centred = lights - lights.mean(axis=1, keepdims=True)
    own = light - light.mean()
    correlation = centred @ own / np.maximum(np.linalg.norm(centred, axis=1) * np.linalg.norm(own), 1e-6)
    score = np.where(overlap >= MIN_SHAPE_OVERLAP, correlation, -1.0)
    best = int(np.argmax(score))
    return names[best] if score[best] >= MIN_PATTERN_CORRELATION else None


def redrawn_region(source, crop):
    tile_id, left, top = source
    redraw = np.asarray(Image.open(TILES / f"{tile_id}.png").convert("RGBA"))
    region = redraw[top * 2:top * 2 + crop.shape[0] * 2, left * 2:left * 2 + crop.shape[1] * 2]
    return region if region.shape[:2] == (crop.shape[0] * 2, crop.shape[1] * 2) else None


def pack(rltiles, gamedata):
    sources, shapes = index_sources(rltiles)
    report = {}
    for atlas in ATLASES:
        sheet = np.asarray(Image.open(gamedata / f"{atlas}.png").convert("RGBA"))
        fine = np.zeros((sheet.shape[0] * 2, sheet.shape[1] * 2, 4), dtype=np.uint8)
        counts = {"redrawn": 0, "recoloured": 0, "scale2x": 0}
        for match in tile_pattern.finditer((gamedata / f"tileinfo-{atlas}.js").read_text()):
            w, h, ox, oy, sx, sy, ex, ey = (int(value) for value in match.groups())
            if ex <= sx or ey <= sy:
                continue
            crop = sheet[sy:ey, sx:ex]
            source = sources.get(pixel_key(crop))
            tile = redrawn_region(source, crop) if source else None
            if tile is not None:
                counts["redrawn"] += 1
            else:
                base = closest_base(crop, shapes)
                region = redrawn_region(base, crop) if base else None
                if region is not None:
                    tile = recolour(region, crop)
                    counts["recoloured"] += 1
                else:
                    tile = scale2x(crop)
                    counts["scale2x"] += 1
            fine[sy * 2:ey * 2, sx * 2:ex * 2] = tile
        Image.fromarray(fine, "RGBA").save(gamedata / f"{atlas}@2x.png", optimize=True)
        report[atlas] = counts
    return report


if __name__ == "__main__":
    rltiles, gamedata = (pathlib.Path(argument) for argument in sys.argv[1:3])
    print("hd tiles", json.dumps(pack(rltiles, gamedata)))
