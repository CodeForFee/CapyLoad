# Board — CapyLoad

One screen. Current truth. Rewritten often. Read this before you edit anything.

**Sprint:** none — `godkit sprint new "<goal>"` opens one

## Roster

Name the **model**, not the tool. One tool runs many models, and cost and capability belong to the
model. These rows are examples — replace them with the models this project actually uses.

| model | tool | can | cost | use for |
|---|---|---|---|---|
| claude-opus-5 | claude-code | repo-wide, shell, plan | high | root cause, multi-file refactor, cutting seams |
| claude-sonnet-5 | claude-code, cursor | repo-wide, shell | mid | scoped edits, tests, review passes |
| codex-5.6-terra | codex | repo, shell | mid | mechanical passes, scripted repeats |
| gemini-3.8-flash | antigravity | repo, browser | low | UI work, verification against a running app |
| commands | — | rg, test suite, tsc | free | every "does X / did it pass" question |

Route by capability first, then cheapest. Delete rows for models this project does not use.

## Now (claims)

| model | scope (file globs) | task | since (UTC) | status |
|---|---|---|---|---|
| claude-opus-5-5 | ui/src/{app.css,Dots.svelte,Detail.svelte}, extension/tag.js, docs/app/** | sticky dialog head/foot, idle glass tag + full quality list, lanes in Dots (worktree claude/ui-polish) | 2026-12-04 | done (released); shipped as v0.3.1 on main |

One owner per file. If your scope overlaps an open row, do not edit — see AGENTS.md.

## Tasks

| id | title | owner | phase | file |
|---|---|---|---|---|

## Bugs

<!-- B-NNN monotonic, never reused. Fixed bugs stay listed with their root-cause location. -->

## Decisions

<!-- One line each: date, what was decided, why, who. These bind the next agent. -->
- 2026-12-02: Tauri pinned to 2.x (3 is alpha); ffmpeg from gyan.dev; DASH via yt-dlp, HLS via own engine. claude-opus-5-5

## Last 3 handoffs

<!-- newest first, trimmed to three -->
- 2026-12-03 claude-opus-5-5 (4029c81d): done. 0.2.0 released. See .agent/log/2026-12-02T1842Z-claude-opus-5-5-4029c81d.md
