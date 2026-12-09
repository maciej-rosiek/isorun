# Offline engine

DCSS's webtiles binary, built for WebAssembly so Isorun can play with no
server. `build.sh` fetches upstream crawl, applies `patches/`, adds `wasm/`,
and builds it; [DEPLOYMENT.md](DEPLOYMENT.md) has the rest.

## License

Each patch modifies one DCSS source file and says at its top what it
changes; `wasm/` holds the files built in beside them. Both are derived from
DCSS and stay under its license, GPLv2 or (at your option) any later
version. They were first adapted from an existing WebAssembly port of DCSS;
`ATTRIBUTION.md` credits it.

## Redrawn tiles

`hd/tiles/` holds every DCSS tile redrawn at twice the detail, by its path under crawl's
`rltiles/`. `build.sh` and `native.sh` pack them into `<atlas>@2x.png` beside the version's
atlases (`hd/pack.py`, which needs python3 with numpy, Pillow and scipy; without them the
engine is built with crawl's tiles alone), and the client draws from those where it finds
them. For games online, whose servers send crawl's atlases alone, the site's deploy packs every
cell of the engines' `@2x` atlases by a hash of its pixels (`hd/online.py`, served under `/hd/`),
and the client makes a server's `@2x` atlases from that (`isorun_client::redrawn`). They are
derived from DCSS's tiles, CC0 like them.
