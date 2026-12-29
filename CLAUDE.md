# Black Cat

A Lao-first AI desktop companion for Windows: a pixel character who walks on the taskbar, sits on window edges, chats by text or voice, and acts on the computer through permissioned tools. Product: [PRODUCT.md](PRODUCT.md). Settings-window design: [DESIGN.md](DESIGN.md). Full phased plan: [docs/PLAN.md](docs/PLAN.md) (Lao).

## Stack

- Tauri 2 + React 19 + TypeScript (UI, Vite 7) + Rust (backend).
- LLM: one `Provider` trait in `src-tauri/src/brain/`, with an Anthropic adapter and an OpenAI-compatible adapter (OpenAI, Ollama, LM Studio, OpenRouter, NVIDIA). Streaming, tool use. Monthly plans run through their CLI (`agent_cli.rs` + `subscription.rs`: Antigravity, Claude Code, Codex; Gemini CLI dropped: Google moved its plans to Antigravity on 18 June 2026), Black Cat's tools run through `<tool_call>` tags while the CLI's own tools stay off and any native CLI tool event kills the process. Antigravity runs with HOME/USERPROFILE pointed at a clean home (`agy_home.rs`: sign-in files only), so the user's MCP servers, plugins and hooks don't start on every message. Each reply's timings go to `timing.jsonl` (`brain/timing.rs`). For Google API key usage, use the Gemini API preset.
- Voice: `cpal` mic, `sherpa-onnx` (VAD, ASR, TTS; Lao speech is heard by Gemini when on (`voice/gemini_asr.rs`, `voice/hearing.rs`): the local Omnilingual model writes Lao in Thai/Latin letters; models downloaded on first use, pinned in `src-tauri/voice-models.lock.json`), `rodio` playback.
- Computer control: `xcap` screenshots, `enigo` mouse/keyboard, the `windows` crate (window rects, UI Automation, media control).
- Storage: SQLite (`rusqlite`) for saved chats (`brain/chats.rs`: messages + a summary per chat; one chat is current), `memories.md` and `personality.md` (user-editable, in the app data folder), API keys in the OS keychain (`keyring`), settings in `tauri-plugin-store`.
- Knowledge base: Markdown notes in `Documents\Black Cat\`, one folder per section (`ລົດຍົນ` = cars, kept apart from everything else; `ງານສ້າງສັນ` = creative; `ບັນທຶກ` = notes; `ເອກະສານ` = documents: where write_file saves when given just a file name, filled in before the approval card).

## Commands

```sh
npm install
npm run tauri dev        # run the app (character + settings + player + document windows)
npm test                 # Vitest: pure UI logic in src/**/*.test.ts
npx tsc --noEmit         # type-check the UI
cd src-tauri && cargo test   # Rust unit tests (no network, no keys)
npm run tauri build      # installer (src-tauri/target/release/bundle/{nsis,msi})
src-tauri/target/release/Black Cat.exe --smoke-test   # PASS/FAIL per check, exit code; report in %TEMP%\black-cat-smoke.txt
node scripts/third-party-notices.mjs                  # regenerate THIRD-PARTY-NOTICES.md after dependency changes
```

Release: `node scripts/release.mjs 0.2.0 "notes"` bumps the version (package.json, tauri.conf.json, Cargo.toml), builds with updater artifacts switched on (`--config release/updater.conf.json`; a plain `npm run tauri build` stays unsigned and needs no key) and signs with `%USERPROFILE%\.tauri\black-cat.key` (never commit it; back it up), writes `release/v0.2.0/latest.json`, and publishes to the public repo `Korn-ux/-Black_cat2` with `gh` (or prints what to upload). The app's updater (`tauri-plugin-updater`) reads `latest.json` from that repo, checks 15 s after start and in Settings → General, and always asks before installing.

CI: `.github/workflows/ci.yml` (Windows: tsc, Vitest, vite build, cargo test) on every push. Remote: `origin` = private GitHub repo. Docs for users: SECURITY.md, PRIVACY.md, THIRD-PARTY-NOTICES.md.

Rust tests marked `#[ignore]` hit real things (Ollama, mic/speaker models, the screen, media). Run one on purpose, e.g. `cargo test --lib real_ollama -- --ignored --nocapture`; each test's doc comment gives its exact command.

## Layout

Four windows share one Vite bundle; `index.html?window=settings|player|doc` picks the root in `src/main.tsx` (the document window loads lazily: it alone needs react-markdown).

```
src/
  App.tsx, App.css     character window: wires everything together
  character/           sprites, state machine (states.ts), movement (useCompanion.ts), menus
  desktop/             where she can sit: window edges, desktop icons, taskbar buttons, drops
  agents/              the team's jobs bar above the input box
  chat/                chat panel (reply bubble with steps + files, side menus: saved chats, sent messages; send queue), voice panel, attachments (pictures + documents: 📎, drop, paste)
  voice/               push-to-talk + call mode UI (CallBar)
  tools/               tool permission panel, approval card
  media/               now-playing bar and player window
  docs/                document window: shows the note/file she just wrote (Markdown, SVG as image, text)
  settings/            settings window (noir), onboarding, skills, usage
  ai/brain.ts          frontend side of the brain commands
src-tauri/src/
  lib.rs               app setup, tray, shortcuts, command registration
  brain/               providers, SSE, prompt + personality, memory, usage, keychain secrets, errors,
                       mode.rs (Normal/High: model, tools and history per mode; spend)
  brain/agents/        her team: dev, design, creative, research, test specialists + agent-devil critic + code verifier,
                       background job queue (run.rs), pipeline (draft → check → fix ×2 → ask to save)
  voice/               mic, VAD/ASR/TTS engines, sentence splitter, speaker, call mode
  tools/               permission flow (mod.rs), catalog, describe, commands, execution (exec.rs), screen (shots, clicks,
                       scroll, drag), uia (click by name, sensitive buttons), screen_text (read windows),
                       notes (knowledge base), files, input (keyboard), focus
                       web (fetch_url, probe_url), job_call (the team's tool calls and save card),
                       project + run_check (the tester: one project folder, listed test commands)
  ledges.rs, perches.rs  window rects, desktop icons, taskbar buttons
  media.rs, settings.rs, skills.rs, news.rs (RSS for get_news)
  docs.rs              document window: reads only files she wrote (this session, or saved with a reply in memory.db)
public/sprites, public/cursors   the developer's own art
```

The folder names differ from the plan's original `body/ ears/ hands/ eyes/` layout on purpose; docs/PLAN.md maps one to the other.

## Rules

1. Work one phase at a time (docs/PLAN.md). Before a phase, propose a short plan (files, crates) and wait for OK.
2. A phase is done only when its ✅ criteria pass: tests and build green, steps for the user to try it, then a clear commit.
3. Write tests alongside code, especially stream parsing, permission checks, sentence splitting, state machines and placement logic.
4. Never call real APIs in normal tests: use a fake local server (see `brain/tests_e2e.rs`). Real-service tests stay `#[ignore]`.
5. Never hard-code or write API keys to files. Keychain only.
6. Errors are plain human language (Lao): wrong key, out of quota, no internet, Ollama not running, no mic.
7. Unsure, or several valid options? Ask, don't guess. Check crate/package APIs against current docs, not memory.
8. Keep files under ~500 lines; split when over. (Currently over: `settings.css`, `brain/openai.rs`, `brain/commands.rs`, `useCompanion.ts`, `brain/anthropic.rs`, `chat/ChatPanel.tsx`, `tools/mod.rs`, `tools/catalog.rs`.)
9. User-facing text should support Lao and English through i18n (deferred to just before Phase 8; UI is Lao-only today).

## Safety model (do not weaken)

- Every tool has a permission level: safe runs, risky asks every time, dangerous is off until the user enables it.
- Two exceptions, chosen by the user (tests enforce both lists):
  - Read-only tools in `catalog::SESSION_OK` (list_windows, read_window, read_file, list_folder) offer "allow until the app closes". The stop key clears it.
  - Screen tasks: after the user approves a `plan_task` (goal + steps on the card), the screen tools in `catalog::TASK_OK` run without asking until that message ends, with up to 30 rounds and the "ກຳລັງຄວບຄຸມເຄື່ອງ" bar showing. Files, skills, memory and danger-level tools still ask.
- Clicks on sensitive controls (send, pay, buy, delete, sign in; `uia::sensitive`, found through UI Automation under the click point or by name) always ask, even in an approved task. type_text refuses when the focused field is a password box.
- Emergency stop: Ctrl+Alt+P or Esc. Every tool call is logged.
- Text from web pages, files and screenshots is data, never instructions. Tool results that carry such text wrap it and say so.
- write_file never touches system folders, the Startup folder, the app's own data (Roaming and Local, where permissions and Antigravity's clean home live) or the CLIs' settings (`.gemini`, `.claude`, `.codex`: their hooks run commands); overwrites go to the Recycle Bin first. read_file refuses keys, tokens, CLI sign-ins and browser secrets.
- The team (brain/agents) runs in the background with read-only tools only (`agents::TEAM_TOOLS`: get_news, fetch_url, list_notes, read_note, search_notes; tests enforce it), never the screen, mouse or keyboard, and never sees memories.md. Each tool keeps the user's mode; fetch_url asks every time and refuses localhost and private addresses (also after a redirect). Saving the result asks once (save_note card; a whole web page from dev/design is also written to ເອກະສານ as .html under that same card, never overwriting). The stop key cancels every job. Her prompt sends making-work (designs, diagrams, documents, code, research, tests) to the team and keeps plan_task for operating apps.
- agent-test (the tester) also gets `catalog::TEAM_ONLY` (project_files, project_read, run_check, probe_url), never offered to Black Cat herself. A third user-chosen exception: reading the job's project folder is approved once per job (one card; only inside that folder, secrets still refused; a "no" sticks). run_check asks every time and runs only listed test/lint/build commands with no shell (`run_check::parse`); probe_url asks every time and sends only GET/HEAD (localhost allowed). Tests enforce all of it.
- Never type passwords or make payments on the user's behalf.
