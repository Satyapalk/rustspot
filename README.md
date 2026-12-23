# RustSpot

Spotify Desktop modding, rebuilt as a native **Rust + GPUI** desktop app.

RustSpot is an independent reimplementation of the SpotX workflow. It talks to the **same
endpoints** (raw GitHub repo feed, GitHub Pages mirror, LoaderSpot version manifest / `latest.json`,
installer CDN workers, ingest worker, Spotify update and Pathfinder endpoints, optional Google Form)
and produces the same kind of patched `xpui.spa` + `Spotify.dll`/`Spotify.exe`, but the whole tool is
a single Rust binary with a GPU-accelerated GPUI interface and its own colour-card design system.

> This is the "new look, same plumbing" version: the flow and APIs match SpotX, the UI layout follows
> the same shape (detect → options → fetch feed → backup → patch `xpui.spa` → patch binary → launch),
> while the cards, palettes and typography are original to RustSpot.

---

## Features

- **One-click patch** of the installed Spotify Desktop (`%APPDATA%\Spotify` or custom folder):
  - downloads the live `patches.json` + JS/CSS helper feed, with bundled offline snapshots as fallback
  - backs up `Apps/xpui.spa`, `Spotify.dll`/`Spotify.exe` and `chrome_elf.dll`
  - restores clean backups automatically when re-patching an already-patched install
  - patches `xpui.js`, `home-v2.js`, `xpui-pip-mini-player.js`, `xpui-routes-search.js`,
    `xpui-routes-playlist.js`, `xpui-routes-desktop-settings.js`, `xpui-desktop-modals.js`,
    `vendor~xpui.js` and `xpui.css` in memory, then rewrites `xpui.spa` atomically
  - injects `spotx-helper/checkVersion.js`, `sectionBlock.js`, `goofyHistory.js` and the
    `lyrics-color` CSS pair (`rules.css` + `colors.css`)
  - builds the `ForcedExp` experiment table for the installed version (enable / disable / custom)
  - applies the binary regex patches (`block_update`, `block_gabo`, `block_gabo2`, …)
- **Install latest Spotify**: resolves `latest.json` → LoaderSpot versions manifest → worker CDN
  installer URL, downloads `SpotifySetup.exe`, runs `/extract`, replaces files while keeping
  `Users/` and `prefs`, and registers the install in the HKCU uninstall registry.
- **Six original colour cards**: Ember Dusk, Tidal Mint, Ultraviolet, Citrus Pop, Rosewater,
  Neon Arcade. Switching a card recolours the entire app immediately and is saved to config.
- **27 lyric colour cards** (the same `themelyrics` palettes as SpotX, bundled offline).
- **Endpoint map**: all 14 endpoints with live "Probe" checks and the resolved latest Spotify version.
- **Activity log** with filtering of version-specific skipped patterns.
- **Headless helpers**: `--selftest` and `--patch-now`.

---

## Requirements

- Windows 10/11 (x64 or arm64; x86 only up to Spotify 1.2.53)
- Rust stable (tested with rustc 1.100.1, edition 2024)
- MSVC build tools as required by the `windows` crates
- Spotify Desktop is **not** required to build or open the app, only to patch it

## Build & Run

```powershell
cd "D:\satya project\rustspot\rustspot"
cargo build --release
.\target\release\rustspot.exe
```

For development:

```powershell
cargo run
```

### CLI helpers

```powershell
rustspot --selftest     # detect Spotify, fetch feeds, compile every regex in patches.json
rustspot --patch-now    # run the full patch pipeline in the terminal (no GUI)
rustspot --help
```

---

## Using the app

1. **Patch** tab: RustSpot scans for Spotify on launch. The hero card shows the detected version and
   folder, whether it is `CLEAN` or `PATCHED`, and which backups exist.
2. Toggle the options you want (saved automatically to
   `%APPDATA%\RustSpot\config.json`).
3. Pick a **colour card** and a **lyrics colour card**.
4. Press **Patch Spotify**. Spotify is closed if running, backups are refreshed, and the stage strip
   (`Detect → Feed → Backup → xpui.spa → Binary → Done`) shows progress live.
5. Press **Launch Spotify** (or start Spotify yourself).
6. Re-running the patch is safe: clean files are restored from backups first, then re-patched with
   the current options.

If Spotify is not installed, press **Install latest Spotify** first (or use the hero button).

### Options

| Option | What it does |
|---|---|
| Premium account | Skips free-tier spoofs (ads, upgrade buttons, product-state mock, binary `block_slots_2/3`) and keeps premium experiments enabled |
| Block Spotify updates | Removes the `desktop-update` endpoint rewrite (`block_update`) |
| Hide podcasts & episodes | `sectionBlock.js` filters podcasts + HomePin disabled + subfeed CSS |
| Hide ad sections on Home | `sectionBlock.js` filters ad-like sections |
| Hide Canvas on Home | `sectionBlock.js` filters canvas cards |
| Developer tools toggle | Unlocks the developer-mode switch in Settings and the product-state hook |
| Hide collaborators icon | Applies the playlist Collaborators patch (non-Premium only) |
| Don't send version check | Does not inject `checkVersion.js` (no update check, no ingest report) |
| Use GitHub Pages mirror | Fetches repo feed files from `spotx-official.github.io` instead of raw GitHub |
| Skip binary patches | Leaves `Spotify.dll` / `Spotify.exe` untouched |

Configuration file (`%APPDATA%\RustSpot\config.json`) also supports `spotify_dir` (custom install
folder), `goofy_url` + `goofy_id` (opt-in history Google Form) and `target_version`.

> **Opt-in history form:** if both `goofy_url` and `goofy_id` are set in `config.json`, RustSpot
> injects `goofyHistory.js` and Spotify will send played track URIs to that Google Form. Leave them
> empty (default) to keep it off.

---

## The 14 endpoints (identical to SpotX)

| # | Category | Endpoint |
|---|---|---|
| 1 | source | `https://raw.githubusercontent.com/SpotX-Official/SpotX/main/<path>` |
| 2 | mirror | `https://spotx-official.github.io/SpotX/<path>` |
| 3 | manifest | `https://raw.githubusercontent.com/LoaderSpot/table/refs/heads/main/table/versions.json` |
| 4 | latest | `https://raw.githubusercontent.com/LoaderSpot/table/refs/heads/main/latest.json` |
| 5 | latest | `https://raw.githack.com/LoaderSpot/table/main/latest.json` |
| 6 | installer | `https://loadspot.amd64fox1.workers.dev/download/spotify_installer-<full>-<arch>.exe` |
| 7 | installer | `https://loadspot.amd64fox1.workers.dev/temporary-download/...` (legacy 1.2.86.502) |
| 8 | latest | `https://spotify-ingest-admin.amd64fox1.workers.dev/api/client/latest` |
| 9 | telemetry | `https://spotify-ingest-admin.amd64fox1.workers.dev/api/client/report` |
| 10 | telemetry | `https://spotify-ingest-admin.amd64fox1.workers.dev/api/client/error` |
| 11 | Spotify | `https://spclient.wg.spotify.com/desktop-update/v2/update` |
| 12 | Spotify | `https://api-partner.spotify.com/pathfinder` |
| 13 | Spotify | `https://api.spotify.com/v1/views/personalized-recommendations` |
| 14 | opt-in | Google Form `formResponse` (only when configured) |

---

## Project layout

```
src/
  main.rs      entry point, window setup, --selftest / --patch-now
  app.rs       GPUI view: sidebar, top bar, tabs (Patch, Colour Cards, Lyrics, Endpoints, Log)
  theme.rs     six colour-card palettes + 27 lyric palettes
  api.rs       endpoint table, HTTP client, feed/version resolution
  options.rs   PatchOptions + AppConfig persistence
  spotify.rs   Spotify detection, PE version reading, process control
  patcher.rs   xpui.spa + binary patch engine (PowerShell-compatible regex replacement)
  worker.rs    background threads + flume channel to the GPUI foreground task
assets/        bundled patches.json, lyric themes, helper JS/CSS, login.spa fallbacks
vendor/        patched gpui-macros 0.3.0 (see below)
```

### Why `vendor/gpui-macros`?

`gpui-macros 0.3.0` calls the still-unstable `str::trim_prefix`; the vendored copy replaces it with
the stable `strip_prefix(...).unwrap_or(...)`. `Cargo.toml` redirects the crate with
`[patch.crates-io]`.

---

## Differences from the SpotX PowerShell script

Everything below is intentional and logged in the Activity Log when relevant:

- **Skipped:** native binary locator patches (`Reset-Dll-Sign` / signature removal,
  `Set-BlockSlotsBinaryPatch`, `Set-CrossfadeEnabledBinaryPatch`).
- **Skipped:** cosmetic minification passes (`MinJs`, `Cssmin`, `MinJson`, `HtmlLicMin`,
  `HtmlBlank`) and Russian translation pruning (`RU` / `offrujs`).
- **Offline fallbacks:** if GitHub/mirror is unreachable, bundled snapshots of `patches.json`,
  helper scripts, lyric CSS and `login.spa` are used instead of aborting.
- **UI:** no free-text fields; `goofy_url`/`goofy_id`, `spotify_dir` and the logged-in
  `lyrics_stat` are edited in `config.json` or the Lyrics tab.
- **Old-theme branch** (Spotify ≤ 1.2.13) is not reproduced; modern builds take the new-theme branch.

## Credits

- [SpotX](https://github.com/SpotX-Official/SpotX) — the original community patcher for Spotify
  Desktop. RustSpot is an independent Rust + GPUI reimplementation of its workflow: the endpoint
  table, patch pipeline and lyric colour palettes all follow SpotX's design. See its
  [repository](https://github.com/SpotX-Official/SpotX) for the PowerShell implementation.

## Disclaimer

RustSpot is an unofficial community tool and is not affiliated with Spotify AB or the SpotX
authors. It modifies Spotify Desktop files on your machine; keep the backups it creates. Use at
your own risk and respect Spotify's terms of service.
