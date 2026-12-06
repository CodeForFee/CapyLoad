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
[What's new](https://codeforfee.github.io/CapyLoad/changes.html) ·
[Report a problem](https://github.com/CodeForFee/CapyLoad/issues) ·
[Tiếng Việt](README.vi.md)

<img src="docs/app.png" width="760" alt="CapyLoad's main window with several downloads running" />

</div>

## Overview

CapyLoad downloads a file over several connections at once and puts it back together intact. It works out how many connections a server handles well, so there is nothing to tune. A browser extension for Chrome and Edge hands it downloads and adds a download bar to videos. yt-dlp, FFmpeg and QuickJS come inside the installer. There is no account, no tracking and no advertising.

## Features

**Speed**
- Up to 128 connections per file. A download starts with one and adds more only while they make it faster; a connection that finishes early takes over half of the longest part still left.
- Servers that limit requests (HTTP 429) are asked less often instead of being retried in a loop.
- Several mirrors of the same file can be used together. Speed limits and download hours are optional.

**Reliability**
- Resumes after a crash or power cut: only data already written to disk counts as done.
- Before resuming, checks that the server still has the same file. If it has changed, CapyLoad asks instead of joining two versions.
- A link that has expired can be replaced without losing what was already downloaded.

**Video**
- A bar on the video in the browser: choose the quality (up to 4K), sound only, MP3 or subtitles. Sizes worked out from the bit rate are shown as "≈".
- Picture and sound delivered separately are joined without re-encoding.
- HLS and DASH streams, at the quality you choose.

**Everyday use**
- Takes over downloads in Chrome and Edge; it can be turned off per site.
- A small window when a download arrives; a list split into video, music, images and other files.
- Queue, download hours, categories, clipboard watching, a look inside ZIP files before downloading, and shutting down the computer when everything is done.
- Light and dark themes, Vietnamese and English.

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
| Video pages | YouTube, Facebook, Instagram, TikTok, X, Vimeo, Dailymotion, Twitch, SoundCloud, Reddit and other sites yt-dlp supports |
| Bilibili | bilibili.com and b23.tv links, including bangumi episodes and videos in parts (`?p=2`); bilibili.tv through the bar on the video |
| Shared links | Public files on Google Drive, Dropbox and OneDrive; files on GitHub |

## Installation

1. Get the installer from the [download page](https://codeforfee.github.io/CapyLoad/download.html) and run it. That page walks through the app and the extension step by step.
2. The installer is not code-signed yet, so Windows SmartScreen may warn you. Choose **More info**, then **Run anyway**.
3. New versions are offered inside the app and installed only if their signature is valid.

### Browser extension

1. In CapyLoad, open **Settings** and press **Open folder** next to the extension.
2. Open `chrome://extensions` or `edge://extensions` and turn on **Developer mode**.
3. Choose **Load unpacked** and select that folder.

This is needed once: the extension renews itself whenever the app is updated. A copy loaded from the zip on the download page does not.

## Performance

Measured on real servers:

| Download | Result |
|---|---|
| 105 MB from a server that limits requests (HTTP 429) | 7 s, against 76 s before the request limit was respected (0.3.2) |
| Google's CDN | 31 MB/s, against 27 MB/s when connections were added before the first ones had sped up (0.3.3) |
| Bilibili, 121 MB at 1080p, picture and sound joined | 4.9 s (0.3.4) |

On a simulated server with 100 ms of delay and 3 MB/s per connection, a 512 MB file took 3.4 s, against 11.7 s for aria2 with 16 connections (measured with version 0.2.0).

CapyLoad gains most when a server limits each connection but allows many. When a server allows only one or two, it is as fast as any other client: no program can go beyond your connection or a server's own limits.

## Privacy and security

- The app connects to GitHub to look for updates to itself and to yt-dlp. Otherwise it connects only where your downloads go. DNS over HTTPS (Cloudflare, 1.1.1.1) is used only if you turn it on.
- Saved passwords and cookies are encrypted with Windows DPAPI and dropped once a download has finished.
- The extension sends the app the address of what you download and the headers needed to repeat the request. On Bilibili it adds only your sign-in cookies, so the qualities your account allows are available.
- Finished files carry the Windows "downloaded from the Internet" mark, so Defender and SmartScreen still check them.
- The browser talks to the app through a named pipe that only your Windows account can open.

## Limitations

- Windows 10 and 11, 64-bit. The extension works in Chrome and Edge.
- DRM-protected video is not supported. CapyLoad does not get around CAPTCHAs, paywalls or a site's own limits: Bilibili's 1080P+, 4K and 60 fps need your own premium account.
- bilibili.tv lets only a browser read its pages, so its videos are downloaded through the bar, at the qualities its player has loaded.
- Video sites change often. If one stops working, please [report it](https://github.com/CodeForFee/CapyLoad/issues).

Please download only what you have the right to keep.

## Building from source

Requirements: Windows, [Rust](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools, Node.js and pnpm.

```powershell
pnpm install
pnpm tools        # yt-dlp, FFmpeg and QuickJS, checked against pinned hashes
pnpm tauri dev
```

Tests:

```powershell
cargo test --workspace
node scripts/test-media.mjs
node scripts/tag-joined.check.mjs
```

Tests that need the real network are marked `ignored`.

| Folder | Contents |
|---|---|
| `crates/engine` | Download engine, independent of Tauri; `capy` is its command-line client |
| `src-tauri` | Windows app: tray, browser bridge, updates |
| `ui` | Interface, Svelte 5 |
| `extension` | Chrome and Edge extension, Manifest V3 |
| `docs` | Website, download page and what's new; `pnpm demo` rebuilds the working copy of the app shown there |
| `scripts` | Tools download, release build, extension checks |

## Acknowledgements

CapyLoad ships [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org) and [QuickJS-NG](https://github.com/quickjs-ng/quickjs) unchanged, as separate programs under their own licences. See [THIRD_PARTY.txt](src-tauri/THIRD_PARTY.txt).
