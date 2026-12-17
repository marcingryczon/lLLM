// The bridge between the window and Rust: a command name that differs on one side fails only in the
// running app (the Angular tests mock TauriService). Here both sides are read and compared.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";

const root = path.join(import.meta.dirname, "..");
const read = (file) => readFileSync(path.join(root, file), "utf8");

/** Commands listed in `generate_handler![…]` (lib.rs). */
function registered() {
  const lib = read("src-tauri/src/lib.rs");
  const list = lib.slice(
    lib.indexOf("generate_handler!["),
    lib.indexOf("]", lib.indexOf("generate_handler![")),
  );
  return new Set(
    [...list.matchAll(/(\w+)\s*,?\s*$/gm)]
      .map((m) => m[1])
      .filter((n) => n !== "generate_handler"),
  );
}

/** Functions marked `#[tauri::command]` anywhere in the backend. */
function declared() {
  const out = new Set();
  const walk = (dir) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.name.endsWith(".rs")) {
        const text = readFileSync(p, "utf8");
        for (const m of text.matchAll(
          /^\s*#\[tauri::command\]\s*(?:(?:\/\/[^\n]*|#\[[^\n]*\])\s*)*pub(?:\([^)]*\))?\s+(?:async\s+)?fn (\w+)/gm,
        ))
          out.add(m[1]);
      }
    }
  };
  walk(path.join(root, "src-tauri/src"));
  return out;
}

/** Commands the window calls (`invoke('name'` in tauri.service.ts — the only place that does). */
function called() {
  const service = read("frontend/src/app/core/tauri.service.ts");
  return new Set(
    [...service.matchAll(/invoke(?:<[^>]*>)?\(\s*'([^']+)'/g)]
      .map((m) => m[1])
      .filter((n) => !n.includes(":")),
  );
}

const missing = (a, b) => [...a].filter((n) => !b.has(n)).sort();

test("every command the window calls exists in Rust", () => {
  assert.deepEqual(missing(called(), registered()), []);
});

test("every registered command is used by the window (an unused one is only a way in)", () => {
  assert.deepEqual(missing(registered(), called()), []);
});

test("every #[tauri::command] is registered", () => {
  assert.deepEqual(missing(declared(), registered()), []);
});
