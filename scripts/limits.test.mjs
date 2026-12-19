// Limits the window checks before it asks Rust: a different number on one side would let the
// window read a file Rust then refuses (or refuse one Rust takes). Both sides are read here.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";

const root = path.join(import.meta.dirname, "..");
const read = (file) => readFileSync(path.join(root, file), "utf8");

/** The value of `name` written as a product of whole numbers (`50 * 1024 * 1024`). */
function constant(source, pattern) {
  const found = source.match(pattern);
  assert.ok(found, `not found: ${pattern}`);
  return found[1].split("*").reduce((product, n) => product * Number(n.trim()), 1);
}

test("the window refuses the same file size as Rust", () => {
  const rust = constant(
    read("src-tauri/src/attachments.rs"),
    /pub const MAX_FILE_BYTES: usize = ([\d\s*]+);/,
  );
  const ui = constant(
    read("frontend/src/app/features/chat/attachments.model.ts"),
    /export const MAX_FILE_BYTES = ([\d\s*]+);/,
  );
  assert.equal(ui, rust);
  assert.equal(rust, 50 * 1024 * 1024);
});
