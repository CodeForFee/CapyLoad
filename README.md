<div align="center">

<img src="docs/icon.png" width="104" alt="CapyLoad icon" />

# CapyLoad

**A free, fast and light download manager for Windows.**

[![Release](https://img.shields.io/github/v/release/CodeForFee/CapyLoad?color=b9650f&label=release)](https://github.com/CodeForFee/CapyLoad/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/CodeForFee/CapyLoad/total?color=b9650f)](https://github.com/CodeForFee/CapyLoad/releases)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-191815)
![Rust, Tauri 2, Svelte 5](https://img.shields.io/badge/Rust-Tauri%202%20%C2%B7%20Svelte%205-191815)

[Download](https://codeforfee.github.io/CapyLoad/download.html) ·
[Try it online](https://codeforfee.github.io/CapyLoad/) ·
[Report a problem](https://github.com/CodeForFee/CapyLoad/issues) ·
[Tiếng Việt](README.vi.md)

<img src="docs/app.png" width="760" alt="CapyLoad's main window with several downloads running" />

</div>

## Overview

CapyLoad splits a file into parts, fetches them over many connections at once, and puts them back together intact. It finds the right number of connections by itself, so there is nothing to tune. Everything it needs is in the installer. There is no account, no tracking and no advertising.

## Features

**Speed**
- Up to 128 connections per file. A connection that finishes early takes over half of the largest unfinished part.
- The number of connections grows while that still helps, and drops when a server asks for less.
- No speed limit by default. Several mirrors can be used at once, and how many downloads run together adjusts by itself.

**Reliability**
- Resumes after a crash or power cut: only data safely written to disk counts as done.
- Checks that the server still has the same file before continuing. If it changed, CapyLoad asks instead of joining two versions.
- An expired link can be replaced without losing what is already there.

**Video**
- A bar on the video itself: choose 4K, Full HD, HD, audio, MP3 or subtitles.
- Picture and sound delivered separately are joined without re-encoding.
- HLS streams and DASH, with the quality you choose.

**Everyday use**
- Takes over browser downloads in Chrome and Edge, one site at a time if you prefer.
- A small window when the browser hands over a download, and a list split into video, music, images and files.
- Queue, schedule, categories, clipboard watching, previews of ZIP contents, sleep or shut down when done.
- Settings on one page. What the app can work out by itself is not asked of you; speed limit, hours and proxy are under Advanced.
- Light and dark, Vietnamese and English.

<div align="center">
<img src="docs/bar.png" width="640" alt="The download bar on a video, listing qualities and sizes" />
<br /><sub>Video shown: Big Buck Bunny © Blender Foundation, CC BY 3.0</sub>
</div>

## Supported sources

| Type | Details |
|---|---|
| Web | HTTP, HTTPS, WebDAV, Metalink, IPFS through a gateway |
| File servers | FTP, FTPS, SFTP |
| Torrents | Magnet links and `.torrent` files, with file selection |
| Streams | HLS (`.m3u8`), DASH (`.mpd`) |
| Video pages | YouTube, Facebook, Instagram, TikTok, X and others known to yt-dlp |
| Shared links | Public files on Google Drive, Dropbox and OneDrive |

## Installation

1. Get the app from the [download page](https://codeforfee.github.io/CapyLoad/download.html) and run it. That page has an illustrated step-by-step guide for the app and the extension.
2. The installer has no code-signing certificate yet, so Windows may warn you. Choose **More info**, then **Run anyway**.
3. Later versions are offered inside the app. An update is installed only if its signature is valid.

### Browser extension

1. In CapyLoad, open **Settings** and press **Open folder** next to the extension.
2. Open `chrome://extensions` or `edge://extensions` and turn on **Developer mode**.
3. Choose **Load unpacked** and select that folder.

This is done once. When the app is updated, from its window or from the extension's own button, the extension renews itself.
The download page also has the extension as a zip file; a copy loaded from there does not update by itself.

## Performance

| Test | CapyLoad | aria2 `-x16` |
|---|---:|---:|
| 512 MB, simulated server, 100 ms delay, 3 MB/s per connection | **3.4 s** | 11.7 s |

CapyLoad is ahead when a server limits each connection and allows many of them. When a server allows only one or two, it performs like any other client. No program can exceed your line or a server's own limits.

Started in the tray, the app uses about 5 MB of memory: the interface is loaded only when you open the window.

## Privacy and security

- The app contacts GitHub to look for updates. Otherwise it connects only where your downloads require.
- Saved passwords and cookies are encrypted with Windows DPAPI.
- Finished files carry the Windows "downloaded from the Internet" mark, so Defender and SmartScreen still check them.
- The browser talks to the app through a named pipe that only your Windows account can open.

## Limitations

- Windows 10 and 11, 64-bit. The extension supports Chrome and Edge.
- DRM-protected video is not supported, and CapyLoad does not bypass CAPTCHAs or paid limits.
- Video sites change often. If one stops working, please [report it](https://github.com/CodeForFee/CapyLoad/issues).

Please download only what you have the right to keep.

## Building from source

Requirements: Windows, [Rust](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools, Node.js and pnpm.

```powershell
pnpm install
pnpm tools        # yt-dlp, FFmpeg and QuickJS, verified by hash
pnpm tauri dev
```

Tests:

```powershell
cargo test --workspace
node scripts/test-media.mjs
```

Tests that use the real network are marked `ignored`.

| Folder | Contents |
|---|---|
| `crates/engine` | Download engine, independent of Tauri |
| `src-tauri` | Windows app: tray, browser bridge, updates |
| `ui` | Interface, Svelte 5 |
| `extension` | Chrome and Edge extension, Manifest V3 |
| `docs` | Website and download page. `pnpm demo` rebuilds the working copy of the app shown there |

<details>
<summary>Releasing</summary>

1. Raise the version in `Cargo.toml`, `src-tauri/tauri.conf.json`, `package.json` and `extension/manifest.json`.
2. Run `pnpm release "What changed"`, then the `gh release create` command it prints.
3. Push `docs` to `main` only once the release is published: the download page links straight to its installer.

`latest.json` in the release is where installed copies look for a new version and its signature. Do not delete it.

The signing key stays outside the repository. Without it, installed copies can no longer be updated.

</details>

## Acknowledgements

CapyLoad ships [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org) and [QuickJS-NG](https://github.com/quickjs-ng/quickjs) unchanged, as separate programs under their own licences. See [THIRD_PARTY.txt](src-tauri/THIRD_PARTY.txt).
