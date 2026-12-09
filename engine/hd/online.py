"""Packs the redrawn tiles of the engines' gamedata (<atlas>@2x.png beside each <atlas>.png, as
pack.py writes them) for the client to redraw a server's atlases with, in a game online
(isorun_client::redrawn): every atlas cell's redraw, by a hash of the cell's own pixels.

    python3 engine/hd/online.py <out folder> <gamedata folder>...

It writes <out>/pack.json ({"id", "sheets", "tiles"}), asked for on every load, and under
<out>/<id>/ the index (index.bin) and the redraws (tiles-<n>.png), which never change under
their id. index.bin is "IRHD", then little-endian u32 version (1) and count, then one record a
cell, by key: u64 key, u16 sheet, x, y, w, h, the redraw being 2w x 2h at x, y of tiles-<sheet>.
A key is the first 8 bytes (little-endian) of the SHA-256 of the cell's width and height (u32)
and its RGBA, a transparent pixel's all zero. A cell whose redraw is its Scale2x, or that is empty, is left out: the client draws
those itself."""

import hashlib
import json
import pathlib
import re
import struct
import sys

import numpy as np
from PIL import Image

ATLASES = ["floor", "wall", "feat", "main", "player", "gui", "icons"]
SHEET_WIDTH = 2048
SHEET_HEIGHT = 4096
tile_pattern = re.compile(r"\{w: (\d+), h: (\d+), ox: (-?\d+), oy: (-?\d+), sx: (\d+), sy: (\d+), ex: (\d+), ey: (\d+)\}")


def cell_key(cell):
    cleared = cell.copy()
    cleared[cleared[..., 3] == 0] = 0
    digest = hashlib.sha256(struct.pack("<II", cell.shape[1], cell.shape[0]) + np.ascontiguousarray(cleared).tobytes()).digest()
    return struct.unpack("<Q", digest[:8])[0]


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


def redraws(gamedata_folders):
    found = {}
    for gamedata in gamedata_folders:
        for atlas in ATLASES:
            fine_path = gamedata / f"{atlas}@2x.png"
            if not fine_path.exists():
                continue
            sheet = np.asarray(Image.open(gamedata / f"{atlas}.png").convert("RGBA"))
            fine = np.asarray(Image.open(fine_path).convert("RGBA"))
            for match in tile_pattern.finditer((gamedata / f"tileinfo-{atlas}.js").read_text()):
                sx, sy, ex, ey = (int(value) for value in match.groups()[4:])
                if ex <= sx or ey <= sy:
                    continue
                cell = sheet[sy:ey, sx:ex]
                if not cell[..., 3].any():
                    continue
                redraw = fine[sy * 2:ey * 2, sx * 2:ex * 2]
                if np.array_equal(redraw, scale2x(cell)):
                    continue
                found.setdefault(cell_key(cell), redraw)
    return found


def shelf_pack(found):
    placed, sheets = {}, [[]]
    x = y = shelf = 0
    for key, redraw in sorted(found.items(), key=lambda pair: (-pair[1].shape[0], pair[0])):
        height, width = redraw.shape[:2]
        if x + width > SHEET_WIDTH:
            x, y, shelf = 0, y + shelf, 0
        if y + height > SHEET_HEIGHT:
            sheets.append([])
            x = y = shelf = 0
        placed[key] = (len(sheets) - 1, x, y, width // 2, height // 2)
        sheets[-1].append((x, y, redraw))
        x, shelf = x + width, max(shelf, height)
    return placed, sheets


def main():
    out = pathlib.Path(sys.argv[1])
    folders = [pathlib.Path(argument) for argument in sys.argv[2:]]
    found = redraws(folders)
    placed, sheets = shelf_pack(found)
    index = b"IRHD" + struct.pack("<II", 1, len(placed)) + b"".join(struct.pack("<QHHHHH", key, *placed[key]) for key in sorted(placed))
    pack_id = hashlib.sha256(index + b"".join(redraw.tobytes() for key in sorted(found) for redraw in [found[key]])).hexdigest()[:16]
    folder = out / pack_id
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "index.bin").write_bytes(index)
    for number, tiles in enumerate(sheets):
        height = max(y + redraw.shape[0] for _, y, redraw in tiles)
        image = np.zeros((height, SHEET_WIDTH, 4), dtype=np.uint8)
        for x, y, redraw in tiles:
            image[y:y + redraw.shape[0], x:x + redraw.shape[1]] = redraw
        Image.fromarray(image, "RGBA").save(folder / f"tiles-{number}.png", optimize=True)
    (out / "pack.json").write_text(json.dumps({"id": pack_id, "sheets": len(sheets), "tiles": len(placed)}) + "\n")
    print("online hd pack", pack_id, len(placed), "tiles in", len(sheets), "sheets")


if __name__ == "__main__":
    main()
