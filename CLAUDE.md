# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

lLLM Desktop — a lightweight Claude-Code-style desktop client for **local LLMs** over an OpenAI-compatible API (TabbyAPI, LM Studio, Ollama, vLLM, llama.cpp). Rust + Tauri v2 backend (`src-tauri/`), Angular 22 standalone + signals frontend (`frontend/`). The README (in Polish) holds the build plan, progress table and risks; keep its "Postęp" table updated when finishing a module.

Target dev setup: TabbyAPI at `http://localhost:5000` with **auth enabled** (API key sent as `Authorization` header), very long context (262144) — streaming must not use hard timeouts.

## Commands

From the repo root (`package.json` proxies into `frontend/`):

```sh
npm run tauri dev            # run the desktop app (starts `ng serve` on :4200 automatically)
npm run tauri build          # build the NSIS per-user installer — only at end of a phase/feature, never per change
npm run app:build           # release exe without the installer (src-tauri/target/release/lLLM.exe)
npm run app                 # run that exe (its data lives next to it, separate from the installed app)
npm start | npm run build    # Angular dev server / production build
npm test                     # Angular tests (Vitest, headless Chromium via Playwright)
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

- `lib.rs` — only the managed `AppState` (`ConfigStore`, `Db`, `OpenAiClient`, `Cancellations`, `Approvals`, `McpPool`) and `run()` with the `generate_handler!` list (plus MCP shutdown on `RunEvent::Exit`).
- `commands/` — `#[tauri::command]`s per feature (`settings`, `sessions`, `chat`, `mcp`). A new command must be registered in `lib.rs` **and** wrapped in `frontend/src/app/core/tauri.service.ts`. `commands/chat.rs` keeps pure, tested helpers (`history_for`, `with_system_prompt`, `transcript_rows`) separate from the Tauri glue.
- `ipc.rs` — structs crossing the bridge (`ChatRequest`, `SettingsPatch`, stream payloads) and event names (`ipc::events`, mirrored by `EVENTS` in `tauri.service.ts`).
- `config.rs` — `AppSettings` persisted to `config.json` in `data_dir()`: **next to the executable** (the folder chosen in the installer), falling back to `%LOCALAPPDATA%\lLLM` only when that folder is not writable (`is_dir_writable` probe; e.g. Program Files). Missing file → defaults written; corrupt file → renamed to `.bak` and defaults used. MCP servers (`mcpServers`) live in this same config.

**Casing rule:** every struct sent to or received from the UI needs `#[serde(rename_all = "camelCase")]` to match `types.ts`. Tauri renames only top-level command arguments, never fields of nested structs, and the Angular tests mock `TauriService`, so a mismatch passes every test and fails only in the running app. Add a serde round-trip test (see `ipc.rs` tests) for each new payload and derive `TS` so the TypeScript type is generated (a mismatch then fails `ng build`). `AppSettings` keeps snake_case `alias`es so older `config.json` files still load. `client::ChatMessage` stays snake_case because it is the OpenAI wire format.
- `db.rs` — rusqlite (bundled) `lLLM.db`, also in the install dir; `sessions` + `messages` (messages carry `tool_calls` JSON, `tool_call_id`, `tool_name`, error flag). Old data (> 1 month) is cleaned up.
- `client.rs` — OpenAI-compatible HTTP client (`/models`, `/chat/completions`, `test_connection`). `normalize_api_base` appends `/v1` to a bare `http://host:port`. Some servers (LM Studio) answer unknown endpoints with **200 + an error body** — never treat a 200 as success without checking the payload.
- `sse.rs` — incremental SSE parser (`SseParser::feed`, `is_done`).
- `stream.rs` — reads a streamed `/chat/completions` body (`consume_stream`): answer, reasoning and `tool_calls` deltas into a `Reply`, cancellable. No Tauri dependency.
- `agent.rs` — `run_agent`: pure tool loop (max `MAX_AGENT_STEPS` = 8 model calls) over a `ToolExecutor`; one model call is a `turn` closure and progress goes to `on_event`, so tests use scripted turns instead of HTTP. Returns the full transcript (assistant turns with `tool_calls`, tool results, answer). The executor used by the app is `mcp_client::AgentTools` (built-in tools from `tools.rs` + MCP tools).
- `tools.rs` — built-in local tools (`tool_specs()` + `execute()`). Every spec must declare `"type": "object"` parameters (LM Studio rejects the whole request otherwise); `get_local_time` returns local time with the UTC offset and the Polish weekday.
- `approval.rs` — when a tool call may run without asking (`decide`: `get_local_time` always; `read_file`/`list_directory` only for absolute paths inside `settings.allowed_dirs`, resolved with `canonicalize`; anything else — incl. future MCP tools — asks) and `Approvals` (calls waiting for the user, per-session "always allow" grants). `run_agent` takes an `approve` gate; `chat_agent` emits `agent/tool` with status `pending` and waits for `resolve_tool_call` (or Stop). Calls that never ran (denied/stopped) still get a tool result, so stored history stays valid.
- `mcp.rs` — MCP server probing for the settings view (stdio: spawn + handshake/list tools; SSE: `GET` expecting 2xx) and `server_command` (how a stdio server is spawned; shared with the client).
- `mcp_client.rs` — MCP for the agent: `McpClient` (stdio JSON-RPC: initialize, tools/list, tools/call; answers server-initiated requests; kills the process tree on drop), `McpPool` in `AppState` (servers stay up between messages, reconnect on config change/exit, shut down on app exit), `AgentTools` = built-in tools + MCP tools exposed as `mcp__<server>__<tool>`. SSE servers are reported via `agent/notice`, not supported yet. MCP tools always need approval (`approval::decide`). Tests spawn a fake MCP server with `node` and skip themselves when `node` is not on PATH.

Chat flow: frontend invokes `chat_stream` (plain streaming) or `chat_agent` (tool mode). The command persists the user message, rebuilds history from the DB, calls the model, persists assistant/tool messages, and communicates results via **events** rather than the return value: `chat/delta` (`{sessionId, delta}`), `chat/done` (`{sessionId, fullText}`), `chat/error`. `chat_agent` streams every model call the same way, emits `agent/tool` (running/done/error per call, with step n/8) and stores the whole transcript via `transcript_rows` (so stored history stays valid for the next request); the UI reloads the history from the DB when an agent run ends. The UI picks `chat_agent` when `settings.agentEnabled`. The chat view only applies events whose `sessionId` matches the reply in flight. The system prompt is prepended per request (`with_system_prompt`), never stored. Model reasoning (`reasoning_content`/`reasoning` delta fields or inline `<think>…</think>`, split by `reasoning.rs`) is streamed as `chat/reasoning`, stored in `messages.reasoning`/`reasoning_ms`, and never sent back to the model. Every running reply registers a `CancelToken` (`cancel.rs`, one per session) — `cancel_chat` trips it; `chat/done` then carries `cancelled: true` and a partial plain-chat reply is stored with `messages.cancelled = 1` (schema migrations live in `db::migrate`).

Rust tests live in `mod tests` inside each file; HTTP is mocked with `wiremock`, filesystem with `tempfile`.

### Frontend (`frontend/src/app/`)

- `core/` — `types.ts` re-exports types **generated from Rust by ts-rs** into `core/generated/` (never hand-write a payload type: derive `TS` + `#[ts(export)]` on the Rust struct, run `cargo test` in `src-tauri/` to regenerate, commit the result; config in `src-tauri/.cargo/config.toml`), `TauriService` (the only place calling `invoke`/`listen`), `AppState` (global signals: session, model, messages, settings, error), `ChatModel`, `ThemeService` (dark/light via CSS variables), `MarkdownService` (marked + DOMPurify). `ConnectionModel` (root-provided) holds the `test_connection` result shared by the title bar, the empty chat state and settings.
- `features/` — `chat`, `sessions` (sidebar), `settings`, `mcp`; each feature splits a signal-based `*.model.ts` (logic, unit-tested) from the component. Routes: `/chat`, `/settings`, `/mcp`.
- `shared/ui/` — presentational components from the v2 mockups (`ErrorBanner`, `ConnectionWarning`, `ReasoningBlock`, `ToolCallCard`, `ConfirmDialog`): inputs/outputs only, no services.
- Rendered Markdown (`[innerHTML]` from `MarkdownService`) is styled globally in `src/styles/_markdown.scss`, not in the chat component. The chat passes it through `bypassSecurityTrustHtml` (Angular's sanitizer would strip the code panel's copy `<button>`/`<svg>`), so **DOMPurify's allow-list in `MarkdownService` is the only sanitizer** — keep it strict (no `on*`/`style` attributes, no `script`/`iframe`).
- Copying goes through `core/clipboard.ts` (`copyText`: Clipboard API with an `execCommand` fallback).
- Styles: design tokens (CSS variables for both themes, WCAG AA contrast) live in `src/styles/_tokens.scss` and mirror the .pen variables; shared buttons (`btn-primary` on `--accent-solid`, `btn-ghost`, `icon-btn`) and `kbd` in `src/styles/_buttons.scss`. Use them instead of per-component button styles — component styles have a 4 kB budget warning.
- **Zoneless** (no zone.js): any state that must re-render the UI must be a signal — plain class fields updated after `await` will not repaint.
- Tests: Vitest in real headless Chromium with `TestBed`/`@testing-library/angular`. There is no `window.__TAURI_INTERNALS__` in the browser, so tests provide a mocked `TauriService` (`{ provide: TauriService, useValue: ... }`) — never call `invoke` directly from components.

UI copy is Polish.

### Security: CSP

`tauri.conf.json` sets a strict CSP for the built app (`devCsp: null` keeps `tauri dev` working). Angular injects component styles as `<style>` tags, so `style-src` needs `'unsafe-inline'` **and** `dangerousDisableAssetCspModification: ["style-src"]` — otherwise Tauri adds a nonce, the browser then ignores `'unsafe-inline'` and every component renders unstyled. Unit tests and `ng serve` run without CSP, so check CSP changes in an installed build. Images are limited to `'self'`/`data:` (remote images in model output do not load).

### Design (binding)

The **v2 mockups are the binding UI spec** — see the "Makiety (wiążące: v2)" section of the README for the screen list and rules. Source of truth is `docs/design/lLLM-design-pen-dev.pen` (encrypted — access only via the pencil MCP tools, never Read/Grep); PNG exports `lLLM-v2-*.png` sit next to it. Screens prefixed `archiwum ·` and PNGs in `design/archive/` are superseded. Colors come only from the .pen tokens (mirror them as CSS variables for both themes). If the UI must deviate from the mockup, update the .pen and re-export the PNG first, then the code.
