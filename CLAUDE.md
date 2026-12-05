# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

lLLM Desktop — a lightweight Claude-Code-style desktop client for **local LLMs** over an OpenAI-compatible API (TabbyAPI, LM Studio, Ollama, vLLM, llama.cpp). Rust + Tauri v2 backend (`src-tauri/`), Angular 22 standalone + signals frontend (`frontend/`). The README (in Polish) holds the build plan, progress table and risks; keep its "Postęp" table updated when finishing a module.

Target dev setup: TabbyAPI at `http://localhost:5000` with **auth enabled** (API key sent as `Authorization` header), very long context (262144) — streaming must not use hard timeouts.

## Commands

From the repo root (`package.json` proxies into `frontend/`):

```sh
npm run tauri dev            # run the desktop app (starts `ng serve` on :4200 automatically)
npm run installer            # (scripts/installer.mjs; `-- --base <update folder URL> --notes "…"` writes latest.json) build the NSIS installer (per-machine, default Program Files, one UAC prompt) (src-tauri/target/release/bundle/nsis/lLLM_<ver>_x64-setup.exe) — only at end of a phase/feature, never per change
npm run app:build           # release exe without the installer (src-tauri/target/release/lLLM.exe)
npm run app                 # run that exe (its data lives next to it, separate from the installed app)
npm start | npm run build    # Angular dev server / production build
npm test                     # Angular tests (Vitest, headless Chromium via Playwright)
npm run test:rust            # cargo test in src-tauri
LLLM_LIVE_BASE=… LLLM_LIVE_MODEL=… npm run test:live   # tests against a running server
```

Single Angular spec (run inside `frontend/`):

```sh
npx ng test --watch=false --browsers=ChromiumHeadless --include src/app/core/chat.model.spec.ts
```

Rust (run inside `src-tauri/`):

```sh
cargo check
cargo test                   # all unit + wiremock integration tests
cargo test sse::             # tests of one module (filter by path/name)
# against a running server (ignored by default):
LLLM_LIVE_BASE=http://127.0.0.1:1234 LLLM_LIVE_MODEL=<id> cargo test live_server -- --ignored --nocapture
```

Phase completion criterion: `cargo test` and `ng test` both green.

## Development rules (from README)

- **Strict TDD**: write a failing test first, then minimal code, then refactor. No production code without a test defining it; bug fixes start with a red test reproducing the bug.
- Prefer `cargo check`/`cargo test`/`ng test` during development; `cargo tauri build` only when an installer or real app-start verification is needed.
- Formatting: Prettier (`frontend/.prettierrc`: width 100, single quotes).

## Architecture

### Backend (`src-tauri/src/`)

- `lib.rs` — only the managed `AppState` (`ConfigStore`, `Db`, `OpenAiClient`, `Cancellations`, `Approvals`, `McpPool`, `startup_notice`, cached model `contexts`) and `run()` with the `generate_handler!` list, file logging (`tauri-plugin-log` → `logs/lLLM.log` next to the config; events and errors only, never conversation text) and MCP shutdown on `RunEvent::Exit`.
- `commands/` — `#[tauri::command]`s per feature (`settings`, `sessions`, `chat`, `mcp`). A new command must be registered in `lib.rs` **and** wrapped in `frontend/src/app/core/tauri.service.ts`. `commands/chat.rs` keeps pure, tested helpers (`history_for`, `with_system_prompt`, `transcript_rows`) separate from the Tauri glue.
- `ipc.rs` — structs crossing the bridge (`ChatRequest`, `SettingsPatch`, stream payloads) and event names (`ipc::events`, mirrored by `EVENTS` in `tauri.service.ts`).
- `config.rs` — `AppSettings` persisted to `config.json` in `data_dir()`: **next to the executable** (the folder chosen in the installer), falling back to `%LOCALAPPDATA%\lLLM` when that folder is not writable (`is_dir_writable` probe) — the default install dir is Program Files (`installMode: perMachine`), so that is the usual case for the installed app; `src-tauri/windows/hooks.nsh` blocks install folders the installer cannot write to. Missing file → defaults written; corrupt file → renamed to `.bak` and defaults used. MCP servers (`mcpServers`, with `env`/`cwd` for stdio) live in this same config. The API key is kept in the Windows Credential Manager (`secret.rs`, `keyring`; entry named after the config path) and blanked in the file; a key found in the file is migrated, and the file keeps it only when the credential store fails. Tests use `MemorySecret`, never the real store.

**Casing rule:** every struct sent to or received from the UI needs `#[serde(rename_all = "camelCase")]` to match `types.ts`. Tauri renames only top-level command arguments, never fields of nested structs, and the Angular tests mock `TauriService`, so a mismatch passes every test and fails only in the running app. Add a serde round-trip test (see `ipc.rs` tests) for each new payload and derive `TS` so the TypeScript type is generated (a mismatch then fails `ng build`). `AppSettings` keeps snake_case `alias`es so older `config.json` files still load. `client::ChatMessage` stays snake_case because it is the OpenAI wire format.
- `db.rs` — rusqlite (bundled) `lLLM.db`, also in the install dir; `sessions` + `messages` (messages carry `tool_calls` JSON, `tool_call_id`, `tool_name`, error flag). History is kept until the user deletes a session (no automatic cleanup). `Db::open_or_recover` never fails start: a corrupt file is moved aside as `*.corrupt-<ms>`, an unusable path falls back to an in-memory DB; the notice reaches the UI via `startup_notice`.
- `client.rs` — OpenAI-compatible HTTP client (`/models`, `/chat/completions`, `test_connection`). `normalize_api_base` appends `/v1` to a bare `http://host:port`. Some servers (LM Studio) answer unknown endpoints with **200 + an error body** — never treat a 200 as success without checking the payload.
- `sse.rs` — incremental SSE parser (`SseParser::feed`, `is_done`).
- `stream.rs` — reads a streamed `/chat/completions` body (`consume_stream`): answer, reasoning and `tool_calls` deltas into a `Reply`, cancellable. No Tauri dependency.
- `agent.rs` — `run_agent`: pure tool loop (`max_steps` from `settings.max_agent_steps`, default `MAX_AGENT_STEPS` = 8, clamped to 1–50) over a `ToolExecutor`; one model call is a `turn` closure and progress goes to `on_event`, so tests use scripted turns instead of HTTP. Returns the full transcript (assistant turns with `tool_calls`, tool results, answer). The executor used by the app is `mcp_client::AgentTools` (built-in tools from `tools.rs` + MCP tools).
- `tools.rs` — built-in local tools (`tool_specs()` + `execute()`). Every spec must declare `"type": "object"` parameters (LM Studio rejects the whole request otherwise); `get_local_time` returns local time with the UTC offset and the Polish weekday. Also `read_file` (character-safe, bounded read), `list_directory`, `search_files` (regex, skips `.git`/`node_modules`/`target`/binaries), `write_file`, `edit_file` (exactly one occurrence) and `run_command` (async via `execute_async`: `cmd /C`, 120 s timeout, `kill_process_tree` on timeout — no `kill_on_drop`, it would orphan the real program).
- `approval.rs` — when a tool call may run without asking (`decide`: `get_local_time` always; `read_file`/`list_directory`/`search_files` only for absolute paths inside `settings.allowed_dirs`, resolved with `canonicalize`; `write_file`/`edit_file`/`run_command`, MCP tools and anything else ask) and `Approvals` (calls waiting for the user, per-session "always allow" grants scoped by `grant_scope`: a file tool's folder incl. subfolders, the exact command line, or the tool name). `run_agent` takes an `approve` gate; `chat_agent` emits `agent/tool` with status `pending` and waits for `resolve_tool_call` (or Stop). Calls that never ran (denied/stopped) still get a tool result, so stored history stays valid.
- `mcp.rs` — MCP server probing for the settings view (stdio: spawn + handshake/list tools; HTTP: real handshake through `McpClient`; SSE: `GET` expecting 2xx) and `server_command` (how a stdio server is spawned; shared with the client).
- `mcp_client.rs` — MCP for the agent: `McpClient` (JSON-RPC over stdio — answers server-initiated requests, kills the process tree on drop — or Streamable HTTP — `POST` per message, JSON or SSE reply, `Mcp-Session-Id`), `McpPool` in `AppState` (servers stay up between messages, reconnect on config change/exit, shut down on app exit), `AgentTools` = built-in tools + MCP tools exposed as `mcp__<server>__<tool>`. Legacy SSE servers are reported via `agent/notice`, not supported. MCP tools always need approval (`approval::decide`). Tests spawn a fake MCP server with `node` and skip themselves when `node` is not on PATH.

Chat flow: frontend invokes `chat_stream` (plain streaming) or `chat_agent` (tool mode). The command persists the user message, rebuilds history from the DB, calls the model, persists assistant/tool messages, and communicates results via **events** rather than the return value: `chat/delta` (`{sessionId, delta}`), `chat/done` (`{sessionId, fullText}`), `chat/error`. `chat_agent` streams every model call the same way, emits `agent/tool` (running/done/error per call, with step n/8) and stores the whole transcript via `transcript_rows` (so stored history stays valid for the next request); the UI reloads the history from the DB when an agent run ends. The UI picks `chat_agent` when `settings.agentEnabled`, `settings.webSearch` or `settings.memoryEnabled`. The chat view only applies events whose `sessionId` matches the reply in flight. The system prompt is prepended per request (`with_system_prompt`), never stored; `chat::full_system_prompt` builds it: `environment_note` (lLLM Desktop on Windows, model, local time, which tools are on, project folder) + the user's prompt/project instructions + the internet note. Model reasoning (`reasoning_content`/`reasoning` delta fields or inline `<think>…</think>`, split by `reasoning.rs`) is streamed as `chat/reasoning`, stored in `messages.reasoning`/`reasoning_ms`, and never sent back to the model. Every running reply registers a `CancelToken` (`cancel.rs`, one per session) — `cancel_chat` trips it; `chat/done` then carries `cancelled: true` and a partial plain-chat reply is stored with `messages.cancelled = 1` (schema migrations live in `db::migrate`).

- `attachments.rs` — files attached in the composer (`ChatRequest.attachments`, base64): images detected by magic bytes go to the model as vision parts (`ChatMessage.images` → `content` parts with `image_url`), PDF/DOCX/PPTX/spreadsheets/text become text appended as `<file name>` blocks (`history_for`). Third-party parsers run under `catch_unwind` (release uses `panic = "unwind"` for that). Stored in the `attachments` table; `inspect_attachment` checks a file before sending, `attachment_image` serves thumbnails.
- `context.rs` — context window (`context_length_in` reads `/models` shapes of vLLM/TabbyAPI/llama.cpp/LM Studio; `settings.context_length` overrides) and `fit_history` (drops whole oldest turns, keeps system prompt and last turn) used by `fit_to_context` before every request.
- Agent safety: `Db::backup_file` (via the `Backup` hook in `AgentTools`) stores a file's original content once per agent reply before `write_file`/`edit_file`; the reply's last assistant message gets `checkpoint_id`, `restore_checkpoint` puts files back. Saved rules (`AppSettings.tool_rules`, `approval::ToolRule`) are checked first by `decide_with_rules` (deny wins → `Approval::Blocked` with the reason for the model); `ToolDecision::AllowAlways` saves `approval::rule_for(call)`.
- `project.rs` — a session pinned to a folder (`sessions.project_dir`, `set_session_project`, native `pick_folder` via `tauri-plugin-dialog`): the folder joins the agent's allowed dirs, `resolve_args` makes relative tool paths absolute and gives `run_command` its `cwd` (applied both in the approval gate and in `AgentTools::exec`), and `AGENTS.md`/`CLAUDE.md` from it is appended to the system prompt (`project::system_prompt`).
- `web.rs` — internet tools behind `settings.web_search` (off by default; "Internet" chip in the composer, Ustawienia → Agent): `web_search` (DuckDuckGo HTML via `scraper`, or `settings.searxng_url` JSON) and `fetch_url` (`html2text`, size-capped; redirects followed by hand and every hop checked by `public_only`, so pages cannot reach the local network). `AgentTools::with_web`/`with_local` (agent mode off + web on = only web tools, no MCP); `approval::decide` lets web tools run without asking (rules still apply); `chat::agent_prompt` appends `web::system_note` (with today's date) to the system prompt.
- `tabby.rs` — TabbyAPI extras on `OpenAiClient`: `server_models` (`/model`, `/model/list`), `load_model`/`unload_model` (admin key: `AppSettings.admin_key`, its own credential-store entry), `count_tokens` (`/token/encode`); 404 = "not supported". Optional samplers (`min_p`, `repetition_penalty`, `seed`) go out only when set (`ChatCompletionRequest::with_sampling`).
- `steer.rs` — steering: `Steering` (per-session inbox in `AppState`) is open while `chat_agent` runs; `steer_chat` pushes a message (false = no run takes it), `run_agent`'s `steer` closure takes them after each tool step, stores them as user turns and emits `agent/steered {count}`. Frontend: `features/chat/queue.model.ts` (`MessageQueue`) — Enter while the model works queues (sent as one message after the reply; returned to the input after Stop or an error), Ctrl+Enter steers the agent (plain chat: stop + send now).
- `updater.rs` — updates from the user's own server via `tauri-plugin-updater`: `manifest_url(settings.update_url)` (anything not ending in `.json` is a folder → `latest.json`, http(s) only), commands `check_update` (`UpdateStatus`) and `install_update` (`update/progress` events, then restart) in `commands/settings.rs`; endpoints are set at runtime (`updater_builder().endpoints`). The minisign public key is in `tauri.conf.json` (`plugins.updater`; `dangerousInsecureTransportProtocol: true` — release builds otherwise refuse `http://` servers, a LAN server usually has no TLS, integrity comes from the signature), the private key at `%USERPROFILE%\.tauri\lllm-updater.key` (never in the repo). `scripts/installer.mjs` signs the build with it (`TAURI_SIGNING_PRIVATE_KEY`; without the key it builds unsigned with `createUpdaterArtifacts: false`) and writes `latest.json` (`scripts/release-manifest.mjs`, tested with `npm run test:scripts`). Before installing, `install_update` saves the notes (`save_pending_notes` → `update-notes.json`); `release_notes` returns them once when that version runs → `WhatsNewDialog` in `App`. Notes come from the `## <version>` section of `CHANGELOG.md` (or `--notes`). Frontend: `core/update.model.ts` (`UpdateModel`, root), quiet check at start in `App` when `updateCheck && updateUrl`, title bar chip → `/settings?tab=updates`.
- `memory.rs` — memory between conversations: `MemoryStore` (`AppState.memory`, `data_dir()/memory/<slug>.md`, `# Title` + text; ids are slugs, anything else is refused) with `list`/`create`/`update`/`delete`/`remember` (same title replaces); tool `remember` in `AgentTools::with_memory` (auto-approved); `system_note` (newest first, `PROMPT_LIMIT`) is appended to the system prompt via `Environment.memory` when `settings.memory_enabled` (default on). The UI sends through `chat_agent` when memory is on (so `remember` is available even with agent mode and internet off). Commands in `commands/memory.rs`; view `features/memory` (`MemoryModel`, route `/memory`, lazy like settings/MCP).
- `title.rs` / `export.rs` — model-written session title after the first exchange (`session/title` event, `settings.auto_title`); session → Markdown (`export_session`, saved to Downloads and revealed in Explorer).
- Replies carry `ReplyStats` (`usage` from `stream_options.include_usage`, time to first token, generation time) in `chat/done` and `messages` columns. `rewind_session` + `ChatRequest.regenerate` implement "Ponów" and editing a user message.

- Performance/reliability conventions: lock `std::sync::Mutex` with `sync::LockExt::lock_ok()` (recovers a poisoned lock — release builds unwind), never `lock().unwrap()`. Streamed text goes to the UI in batches (`stream::StreamBatcher`, every `EMIT_EVERY` = 25 ms; the rest is flushed before `chat/done`). SQLite runs WAL + `synchronous=NORMAL`, `foreign_keys=ON`, `busy_timeout`; `now_ms()` is strictly increasing. HTTP clients have `CONNECT_TIMEOUT` (10 s) and TCP keepalive but no overall timeout. `McpClient` caches `tools/list` per connection.

Rust tests live in `mod tests` inside each file; HTTP is mocked with `wiremock`, filesystem with `tempfile`.

### Frontend (`frontend/src/app/`)

- `core/` — `types.ts` re-exports types **generated from Rust by ts-rs** into `core/generated/` (never hand-write a payload type: derive `TS` + `#[ts(export)]` on the Rust struct, run `cargo test` in `src-tauri/` to regenerate, commit the result; config in `src-tauri/.cargo/config.toml`), `TauriService` (the only place calling `invoke`/`listen`), `AppState` (global signals: session, model, messages, settings, error), `ChatModel`, `ThemeService` (dark/light via CSS variables), `MarkdownService` (marked + DOMPurify). `ConnectionModel` (root-provided) holds the `test_connection` result shared by the title bar, the empty chat state and settings; `verifyModel` checks the chat's model (on the server's list and, on TabbyAPI, loaded) → state `warn` with `modelIssue`; a typed name the server does not know is replaced by the server's obvious model (TabbyAPI's loaded one, or the only one listed) and saved — `App` runs it once the connection is known, on every model change and after loading a model from the panel.
- `features/` — `chat`, `sessions` (sidebar), `settings`, `mcp`; each feature splits a signal-based `*.model.ts` (logic, unit-tested) from the component. Routes: `/chat`, `/settings`, `/mcp`.
- `shared/ui/` — presentational components from the v2 mockups (`ErrorBanner` (+ optional „Zamknij”), `ConnectionWarning`, `ReasoningBlock`, `ToolCallCard`, `ConfirmDialog`, `WhatsNewDialog`, `AttachmentChip`): inputs/outputs only, no services.
- `features/chat/` also holds `attachments.model.ts` (files picked/dropped/pasted → base64 → `inspect_attachment`) and `stats.ts` (reply stats line, context used). Shortcuts (Ctrl+N/,/K) live in `App.onShortcut`; Ctrl+K bumps `AppState.searchFocus`.- Rendered Markdown (`[innerHTML]` from `MarkdownService`) is styled globally in `src/styles/_markdown.scss`, not in the chat component. The chat passes it through `bypassSecurityTrustHtml` (Angular's sanitizer would strip the code panel's copy `<button>`/`<svg>`), so **DOMPurify's allow-list in `MarkdownService` is the only sanitizer** — keep it strict (no `on*`/`style` attributes, no `script`/`iframe`).
- Web links: `features/chat/sources.ts` (`sourcesByAnswer`) derives each answer's sources from the stored tool messages (pages read with `fetch_url`, else the first `web_search` results) — shown as the „Źródła” row under the reply. Links (sources and `<a>` in model output, intercepted in `onFeedClick`) open via the `open_url` command (`web::openable`: http(s) only) — never let the webview navigate.
- Copying goes through `core/clipboard.ts` (`copyText`: Clipboard API with an `execCommand` fallback).
- Styles: design tokens (CSS variables for both themes, WCAG AA contrast) live in `src/styles/_tokens.scss` and mirror the .pen variables; shared buttons (`btn-primary` on `--accent-solid`, `btn-ghost`, `icon-btn`) and `kbd` in `src/styles/_buttons.scss`. Use them instead of per-component button styles — component styles have a 4 kB budget warning.
- Chat rendering: `ChatComponent.render()` caches `SafeHtml` per message text (same object → Angular never rewrites that `innerHTML`; do not call `MarkdownService` directly in templates); the live reply uses the `liveHtml` computed; streamed fragments are buffered and applied every `STREAM_FRAME_MS` (flushed before tool/done/error events). Perf tests in `chat.component.spec.ts` count renders.
- **Zoneless** (no zone.js): any state that must re-render the UI must be a signal — plain class fields updated after `await` will not repaint.
- Tests: Vitest in real headless Chromium with `TestBed`/`@testing-library/angular`. There is no `window.__TAURI_INTERNALS__` in the browser, so tests provide a mocked `TauriService` (`{ provide: TauriService, useValue: ... }`) — never call `invoke` directly from components.

UI copy is Polish.

### Security: CSP

`tauri.conf.json` sets a strict CSP for the built app (`devCsp: null` keeps `tauri dev` working). Angular injects component styles as `<style>` tags, so `style-src` needs `'unsafe-inline'` **and** `dangerousDisableAssetCspModification: ["style-src"]` — otherwise Tauri adds a nonce, the browser then ignores `'unsafe-inline'` and every component renders unstyled. Unit tests and `ng serve` run without CSP, so check CSP changes in an installed build. Images are limited to `'self'`/`data:` (remote images in model output do not load).

### Design (binding)

The **v2 mockups are the binding UI spec** — see the "Makiety (wiążące: v2)" section of the README for the screen list and rules. Source of truth is `docs/design/lLLM-design-pen-dev.pen` (encrypted — access only via the pencil MCP tools, never Read/Grep); PNG exports `lLLM-v2-*.png` sit next to it. Screens prefixed `archiwum ·` and PNGs in `design/archive/` are superseded. Colors come only from the .pen tokens (mirror them as CSS variables for both themes). If the UI must deviate from the mockup, update the .pen and re-export the PNG first, then the code.
