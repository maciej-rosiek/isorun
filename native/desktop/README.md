# Isorun on the desktop

`package.sh` packages the app with the offline engine beside it (`engine/`, where
`client::engine` looks first), into `native/target/release-packages/`:

- `linux`: `Isorun-linux-x86_64.tar.gz` (a folder) and `Isorun-x86_64.AppImage`
  (with a `.zsync` for AppImageUpdate, from this repository's latest release).
- `windows`: `Isorun-win-x64.zip`, cross-compiled with mingw-w64.

Build the engine first: `engine/native.sh stable` (Linux) or `engine/native.sh stable --target
windows`.

That packaged engine is the app's stable. The app downloads the others into its data folder
(`engines/<channel>/<build>/`, `client/src/engine/native/store.rs`) when the player asks on the
Offline versions screen: trunk, and a stable newer than the packaged one (the newer of the two
plays). `.github/workflows/isorun-engine-native.yml` builds both channels for `linux-x86_64` and
`windows-x64` nightly and publishes each as `crawl-<channel>-<target>-<build>.tar.gz` with its
pointer `engine-<target>.json` (`engine/pack-native.mjs`) on the prereleases `engine-stable` and
`engine-trunk`. The app reads the pointers at most every ten minutes and offers a build that
differs from its own as an update; saves stay per release (`saves/crawl-0.35`, `saves/crawl-trunk`),
so an update keeps them. `ISORUN_ENGINE_RELEASES` points the app at another place laid out as
`<base>/engine-<channel>/<file>` (a local server, to test). `.github/workflows/isorun-desktop.yml` builds them and adds them to a published
release; the app's Get the app screen and `STEAM.md` link them by these names from the latest
release. The AppImage's update information (`gh-releases-zsync|maciej-rosiek|isorun|latest|
Isorun-x86_64.AppImage.zsync`) lets AppImageUpdate, Gear Lever or AppImageLauncher update it
in place; the app does not update itself.
