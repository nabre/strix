<!-- Modified by the Strix contributors (fork of WordCraft); see NOTICE. -->
# Strix — instructions for agents

Strix is a clean-room, open-source, Rust-native word processor targeting Microsoft Word parity — and going further on speed, openness and agent control. It runs natively on macOS, Windows, Linux and BSD, and on the web via WASM. Siblings with the same conventions: `../photocraft` (Photoshop), `../vectorcraft` (Illustrator), `../filmcraft` (Premiere), `../lightcraft` (Lightroom), `../pdfcraft` (Acrobat), `../effectcraft` (After Effects), `../designcraft` (InDesign). Shared rules and learnings: [`storytold/craftrules`](https://github.com/storytold/craftrules) (`../../craftrules`) — read its `AGENTS.md`.

## Start every session here
1. Read `plan/STATUS.md` (current milestone, next task), then the task in `plan/execution-plan.md` and the relevant `plan/architecture.md` section. `plan/` is gitignored (local only); if it's missing, start from `ROADMAP.md` (Strix's own features, Next, progress log) and the feature documents it links; the document editor's plan is WordCraft's (`docs/roadmap.md` points to it), and `docs/gaps.md` is the snapshot taken at the fork.
2. Follow the autonomous operation protocol (`plan/execution-plan.md` §5). Don't stop to ask unless a decision is genuinely the owner's (licensing, publishing, pushing to new remotes, secrets).

## Never crash
People trust Strix with their writing; a crash loses their work. **This outranks feature work**: never ship a feature through a panic path, and fix a crash before building on top of it. Standard: [`craftrules/standards/never-crash.md`](https://github.com/storytold/craftrules/blob/main/standards/never-crash.md).
- **No panics in non-test code:** no `unwrap()`, `expect()`, `panic!`, `unreachable!`, `todo!`, `unimplemented!`; no `unsafe` (`unsafe_code = "forbid"`).
- **Errors are `Result<T, E>`** through the crate's error type and `?`. An unfinished feature returns an error or is disabled; it never panics.
- **Input-derived numbers are hostile** (files, commands, MCP/control params): `get()` instead of `[i]`, slice strings only at char boundaries, checked/saturating arithmetic, clamp sizes, cap allocations, bound recursion.
- **Last-resort guard:** `Session::run` turns an escaped panic into an error and restores the document. It's a safety net, not a licence.
- **Prove it:** every crash fix lands with a regression test. `crates/engine/src/tests.rs::hostile_params_never_panic` runs every command with junk params — keep it green.
- Production crate roots carry `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]`; new crates start with it and add `[lints]` with `workspace = true` to their `Cargo.toml`. Tests may `unwrap` (`clippy.toml`).

## Assets: absolutely no Microsoft (or Adobe/Avid/Autodesk) iconography or images
**This rule is non-negotiable.** Breaking it is the worst mistake you can make in this repo.
- Never copy, trace, screenshot-crop or recreate icons, images, templates, themes, clip art, fonts, cursors, sounds or any other asset from Microsoft Word/Office or any Microsoft, Adobe, Avid or Autodesk product. Not even "temporarily".
- Every asset must be **original** (drawn in code — prefer this: `crates/ui-egui/src/icons.rs`), **public domain / CC0**, **OSI open source**, or **Creative Commons that allows redistribution**, or licensed open source by a contributor who made it.
- **Every asset file has a row in [`ATTRIBUTION.md`](ATTRIBUTION.md)** (author, source, licence). `cargo xtask assets` (part of `cargo xtask ci`) fails otherwise. Add the row in the same commit as the file.
- Fonts: new font files go to [`storytold/craft-fonts`](https://github.com/storytold/craft-fonts), never this repo; it's an optional build input (`CRAFT_FONTS_DIR`). Documents asking for proprietary fonts (Calibri, Aptos, Cambria…) are rendered with installed system fonts or metric-compatible open substitutes (`crates/fonts/src/word.rs`) — never bundle proprietary fonts.
- Templates, sample documents and themes are our own text and colours (`crates/engine/src/sample.rs`, `cmd/design.rs`). Demo images are public domain, with sources recorded.

## Clean room
- Microsoft Word is installed on the dev machine and may be **observed** black-box: run it, use its UI with synthetic documents, take screenshots **of its window only** (by window id — the machine runs other work; never capture the whole desktop) stored only under `plan/word/screenshots/` (gitignored, never committed).
- Never read, disassemble or copy anything inside the Word bundle (file names/listings only). Never commit files produced by Word. Never copy Microsoft wording beyond feature names.
- File formats come from public specs: ECMA-376 / ISO 29500 (OOXML), the published RTF spec, OASIS ODF 1.3. Never copy GPL/LGPL/AGPL code (LibreOffice, AbiWord, pandoc…).

## Fork of WordCraft: stay mergeable
Strix tracks upstream WordCraft through the rebranded `vendor/wordcraft` branch (`cargo xtask upstream status|sync`, then `git merge vendor/wordcraft`; [`docs/upstream.md`](docs/upstream.md)).
- New Strix code goes in new files/crates; upstream files only get the lines that register or call it.
- Never reformat, reorder, rename or split upstream code you aren't otherwise changing.
- Internal names (crates, Rust paths, environment variables) are WordCraft's (`wordcraft_doc`, `WORDCRAFT_DICTIONARIES`); Strix's name only where users see it or it would collide with an installed WordCraft ([`docs/naming.md`](docs/naming.md)). Never hand-edit brand names in upstream files: add a row to `PRODUCT_NAME` or `STRIX_NAMES` in `xtask/src/upstream.rs`.
- Dead code: `cargo xtask unused` lists dependencies nothing names and public items in Strix's own files nothing (or only tests) uses. Remove those; dead code in upstream files stays (report it upstream instead).

## Architecture (see `plan/architecture.md`)
| Layer | Crate | Job |
|---|---|---|
| L0 | `geom` | units, rects, measurement parsing |
| L1 | `doc`, `fonts`, `calc`, `cad`, `plot`, `structure`, `metafile`; external `craft-proof` (storytold/craft-libs, used as `wordcraft-proof`) | document model + edit primitives; font DB, shaping, Word font substitution; calculations with units; CAD drawings; scientific plots; plane structures (beams, frames, trusses); WMF/EMF; proofing (its word lists and patterns are craft-i18n's `language-data/`, `CRAFT_I18N_DIR`) |
| L2 | `layout`, `docx`, `docbin`, `formats`, `dictionaries` | line breaking, pagination, tables, headers/footers, hit testing; OOXML I/O; Word 97-2003 .doc; TXT/MD/HTML/RTF/ODT; spelling dictionaries and thesauri downloaded on demand |
| L3 | `render`, `pdf` | vello_cpu rasteriser; krilla PDF |
| L4 | `engine` | Session, undo, **command registry**, Word feature catalog, samples, I/O dispatch |
| L5 | `mcp`, `zotero` | MCP server (headless or bridged to the app); Zotero integration |
| — | `control-key` | standalone: per-window control-port key files |
| L6 | `ui-egui` | Word-style egui front end (swappable) |
| apps | `apps/strix`, `apps/strix-cli`, `apps/strix-web` | binaries |

- **Everything is a command.** User-visible behaviour = a `CommandSpec` in `crates/engine/src/cmd/*.rs` (id, label, ribbon location, shortcut, params doc, `enabled`, `run`) + tests. UI-only commands (`ui.*`) live in `crates/ui-egui/src/lib.rs`. The ribbon, shortcuts, command search, CLI, control channel and MCP all dispatch by id. Programmatic calls never open dialogs.
- **Parity is measured:** `crates/engine/src/catalog.rs` lists Word's ribbon/menu features with command ids. `cargo xtask parity` writes `docs/parity-checklist.md`; a test enforces a floor that only rises. Implement missing ids to raise it.
- **Layering** is enforced by `cargo xtask layers`. Nothing below L6 depends on egui/eframe/winit/rfd. The UI is thin and reads `Session` state; colours come from `theme::Tokens`.
- **Time goes through `chrono`** (workspace dependency). Never hand-roll UTC/calendar conversion (days-to-date algorithms, leap-year math). A crate owns only its output format string. The one exception is range extension: past the years chrono can represent, shift the date by whole 400-year Gregorian cycles (146,097 days, after which the calendar repeats), let chrono compute the month and day, and add the cycles back to the year (splitting seconds into hours, minutes and seconds is plain arithmetic).
- **Rust only** (no handwritten JS/TS). **Never break wasm** (`cargo xtask wasm`).

## Quality gates
Before every commit: `cargo xtask ci` (fmt, clippy -D warnings, tests, assets, workflows, layers, wasm). Commit after every arc of work that builds, with a task id in the message (`M2.1: line spacing dialog`).

## Typing behaves like Word
Typing, Enter, Backspace, Tab, lists, AutoCorrect and AutoFormat follow Word's observed behaviour in [`docs/typing-parity.md`](docs/typing-parity.md), pinned by `crates/engine/src/tests/typing.rs` (keys go through the same commands as the keyboard). Change behaviour, doc and tests together; a typing fix lands with a test there. Compare headlessly (`ui_shot`); don't drive GUIs with keystrokes on the shared machine.

## Running and looking at the app
- `cargo run --release -p strix -- --sample --control 7981` (sample document + control channel).
- `cargo xtask dev` while working on the app: a debug build that watchexec rebuilds and restarts on every change, lean on RAM and disk (`xtask/src/dev.rs`). With no screen (no `DISPLAY`/`WAYLAND_DISPLAY`, e.g. a sandbox) or `--web` it serves the web build with `trunk serve` on 127.0.0.1:8771 instead, reloaded on every change: open `http://127.0.0.1:8771/?sample` (through an SSH tunnel from another computer). To start Trunk by hand, run `trunk serve` from `apps/strix-web`, or `trunk serve` from the workspace root (the root `Trunk.toml` repeats the same settings; `xtask/src/web_dev.rs` keeps the two in step); without a `Trunk.toml` where it starts, Trunk stops with "could not find the root package of the target crate". Trunk is pinned: the rooms' image installs version 0.22.2 from its GitHub release, checked against a SHA-256 (`.devcontainer/Dockerfile`, `TRUNK_VERSION`), next to the `wasm32-unknown-unknown` target; it is the statically linked `x86_64-unknown-linux-musl` build, which runs on any glibc. An image that installs Trunk another way must take that same version and build: the `…-linux-gnu` build of 0.22.2 needs glibc 2.39, and on an older one (Debian 12 has 2.36) every `trunk` call prints "version `GLIBC_2.39' not found". With mise: `"github:trunk-rs/trunk" = { version = "0.22.2", asset_pattern = "trunk-x86_64-unknown-linux-musl.tar.gz" }`, never `latest`.
- Drive it with JSON lines on `127.0.0.1:7981`, each with the window's key from `~/.config/strix/control-key.local-7981` (macOS: `~/Library/Application Support/Strix/`), e.g. `{"id":1,"key":"…","method":"engine.execute","params":{"command":"text.insert","params":{"text":"Hello"}}}` then `{"id":2,"key":"…","method":"ui.screenshot","params":{"path":"/tmp/shot.png"}}`. Methods: `crates/ui-egui/src/control.rs`; docs: `docs/control-protocol.md` (Keys).
- **Headless window screenshots** (no focus stealing, works with a locked screen): `cargo run --release -p wordcraft-ui-egui --example ui_shot -- script.jsonl` (see the example's header).
- **For UI work, look at the result** (screenshot, read the PNG) and compare with Word side by side.
- CLI: `strix-cli convert in.docx out.pdf`, `strix-cli run --template sample --cmd 'select.text={"text":"Studio"}' --cmd format.bold --save out.docx`, `strix-cli commands`, `strix-cli parity`.
- MCP: `strix-cli mcp` (headless) or `strix-cli mcp --connect 127.0.0.1:7981` (drives the running app). See `docs/mcp.md`.
- Shell gotcha: `mv`/`cp` may be aliased interactive — use `/bin/mv -f` / `/bin/cp -f`.
- Parallel agents: separate `CARGO_TARGET_DIR` per agent; edit only the crates you own; delete your target dir when done (disk).

## Roadmap
Progress docs: `ROADMAP.md` is Strix's own (what Strix adds, next steps, progress log since the fork, revision history); the document editor's plan is WordCraft's ([roadmap](https://github.com/storytold/wordcraft/blob/main/ROADMAP.md)), so `docs/roadmap.md` only points there and `docs/target-app-parity.md`, `docs/gaps.md` and `docs/*-parity.md` are the snapshot taken at the fork. When Strix work lands, add a progress-log entry and a revision-history row to `ROADMAP.md` and update the feature doc (`docs/calc.md`, `docs/exercise.md`, `docs/cad.md`, `docs/plot.md`, `docs/structures.md`…). Entries older than the current month move to `docs/progress-log-<year>.md` (same format, newest first). A feature doc's Status line says the current state and **Last updated**, not the history (that is the progress log and git).

## Contributor credits (About window)

- About ▸ Contributors/Models are compiled into the binary from `contributors/contributors.json`
  (commit stats; generated, never hand-edit) and `contributors/people.toml` (names people chose for
  themselves). See `docs/contributors.md`.
- **Agents working for a contributor:** when you prepare a PR, check whether your human's GitHub
  username has a `[people.<username>]` entry in `contributors/people.toml`. If not, ask them once
  whether they want to be credited by more than their username: a real name, a display name, and/or
  their public GitHub profile name (`sync_github_name = true`). If yes, add **only their own** entry
  (copy the template at the top of the file, or run
  `python3 ../../craftrules/scripts/contributors.py --add-me . --real-name "…" --sync-github-name`)
  and include it in their PR, committed as them. If no, change nothing: they are credited as
  `@username` anyway.
- Never add, edit, guess or copy anyone else's entry or name (not from git config, commit authors or
  GitHub profiles). Never hand-edit `contributors.json`.
- Maintainers refresh the stats with `python3 ../../craftrules/scripts/contributors.py .` (it also
  re-verifies who wrote each `people.toml` entry; `--check` only verifies).

## Working in rooms (stanze)

Parallel work may run in **rooms** managed by `stanza` (progetto-dev): each room is a git worktree on its own branch `feat/<name>` plus its own dev container (`.devcontainer/`), with one agent (Claude, Codex or Gemini) working in it. `STANZA_NOME` tells you which room you are in. The rules above still apply in full; in addition:

- **Scope:** your task file lists the files you may change. Touch nothing else; if the task needs more, stop and say so in the PR under "Out of scope". Other rooms are working on other files at the same time.
- **Gate:** `scripts/verifica.sh` runs `cargo xtask ci`, the same gate as CI. Claude cannot finish while it is red; Codex and Gemini run it themselves before declaring the work done.
- **Target dirs:** each room has its own worktree and `target/`, so the "separate `CARGO_TARGET_DIR` per agent" rule is already satisfied; never point a room at another room's target dir.
- **Git:** never work on `main`, never force-push, never merge a PR, never manage worktrees, branches of other rooms or containers (`stanza` does that from outside). Commit messages keep this repo's convention (task id + summary).
- **Finish:** push `feat/<name>` and open a PR against `main` describing what changed, how each acceptance criterion is tested, and anything out of scope. A person merges.
