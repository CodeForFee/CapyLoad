# Brief — CapyLoad

A new project has no code to map, so this file stands in for `.agent/MAP.md` until there is.

## What this is

Free IDM-style download manager for Windows: maximum speed, every common download type, very light.

## Who it is for

Windows users who want IDM-class speed and browser capture without paying, with zero tuning.

## Stack

Rust engine (`crates/engine`, no Tauri dependency), Tauri 2.x (NOT 3 alpha), Svelte 5 + Vite, hand-written CSS,
MV3 extension in plain JS. reqwest 0.13 + rustls, SQLite, librqbit, suppaftp, russh.

## Hard constraints

- Windows 10/11 x64 (ARM64 build too). No 32-bit.
- No throttling by us: speed limiter exists, off by default. Self-tunes to disk, RAM, CPU and network.
- Never corrupt a file: validate Content-Range and ETag, checkpoint only flushed bytes.
- Budgets: tray RAM <= 30 MB, window RAM <= 180 MB, idle CPU ~0.
- yt-dlp, ffmpeg and QuickJS ship in the installer (user's decision, 2026-12-03): install once, everything works.
  `pnpm tools` fills src-tauri/tools with hash-pinned copies; yt-dlp refreshes itself when extraction fails.
- No push or publish without the user asking.

## Non-goals

DRM circumvention, CAPTCHA bypass, evading paid-host quotas, macOS/Linux, Firefox.

## Definition of done

`cargo test --workspace` passes, and `capy get <url>` survives a hard kill + resume with a matching SHA-256.
(First sprint; later milestones are in the approved plan.)

## Open questions

- Code signing certificate, extension store account, updater hosting and key: the user decides later.
