// Starts a copy of the built lLLM.exe from a temporary folder — so with its own settings, database
// and browser data, apart from the installed app — against a stand-in model server, and gives the
// helpers to click through it. Used by smoke.mjs (tests) and shots.mjs (pictures for the page).
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { startMock } from './mock-server.mjs';

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const EXE = path.join(ROOT, 'src-tauri', 'target', 'release', 'lLLM.exe');

if (process.platform !== 'win32') {
  console.log('This drives WebView2, so it runs on Windows only.');
  process.exit(0);
}
if (!existsSync(EXE)) {
  console.error('No built app. Run first: npm run app:build');
  process.exit(1);
}
const { chromium } = createRequire(path.join(ROOT, 'frontend', 'package.json'))('playwright-core');
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export function check(ok, what) {
  if (!ok) throw new Error(what);
}
export async function until(what, test, ms = 15_000) {
  const end = Date.now() + ms;
  for (;;) {
    const value = await test();
    if (value) return value;
    if (Date.now() > end) throw new Error(`waited too long for: ${what}`);
    await sleep(100);
  }
}
const freePort = () =>
  new Promise((done) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const { port } = s.address();
      s.close(() => done(port));
    });
  });

export const home = mkdtempSync(path.join(tmpdir(), 'lllm-smoke-'));
export const appDir = path.join(home, 'app');
// The copy keeps its data in its own temporary folder — said outright, so an LLLM_DATA_DIR of the
// shell (or the lLLM-dev rule for builds in target) can never point it at real data. Child
// processes started by the scripts (second start, perf) inherit it.
process.env.LLLM_DATA_DIR = appDir;
export let mock, page;
/** Errors of the page since the last `problems.length = 0`. */
export const problems = [];
let app, browser;

/** Puts the app and its settings in the temporary folder and starts the model server. */
export async function prepare({ server, settings } = {}) {
  mkdirSync(appDir);
  copyFileSync(EXE, path.join(appDir, 'lLLM.exe'));
  mock = await startMock(server);
  const config = {
    apiBase: `${mock.url}/v1`,
    apiKey: '',
    language: 'pl',
    agentEnabled: true,
    tray: false,
    quickAskShortcut: '',
    updateCheck: false,
    notifications: false,
    ...settings,
  };
  writeFileSync(path.join(appDir, 'config.json'), JSON.stringify(config));
}

export async function start() {
  const port = await freePort();
  app = spawn(path.join(appDir, 'lLLM.exe'), {
    cwd: appDir,
    env: {
      ...process.env,
      LLLM_DATA_DIR: appDir,
      WEBVIEW2_USER_DATA_FOLDER: path.join(home, 'webview'),
      // A made-up microphone, so dictation runs without asking and without hearing the room.
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port} --use-fake-device-for-media-stream --use-fake-ui-for-media-stream`,
    },
  });
  browser = await until('the app window', () =>
    chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(() => null),
  );
  page = await until('the app page', () =>
    browser
      .contexts()
      .flatMap((c) => c.pages())
      .find((p) => p.url().includes('tauri.localhost')),
  );
  page.setDefaultTimeout(10_000);
  page.on('pageerror', (e) => problems.push(`page error: ${e.message}`));
  page.on('console', (m) => {
    if (m.type() === 'error') problems.push(`console: ${m.text()}`);
  });
  await page.locator('.chat-composer textarea').waitFor();
}

export async function stop() {
  await browser?.close().catch(() => {});
  if (!app || app.exitCode !== null) return;
  const ended = new Promise((r) => app.once('exit', r));
  // Only our own copy and what it started.
  spawnSync('taskkill', ['/PID', String(app.pid), '/T', '/F']);
  await ended;
}

export const invoke = (command, args = {}) =>
  page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [command, args]);
export const button = (name, scope = page) => scope.getByRole('button', { name }).first();
export const asked = (tag) => mock.requests.filter((r) => r.question?.includes(tag) && !r.title);

export async function ask(text) {
  await page.locator('.chat-composer textarea').fill(text);
  const before = mock.requests.length;
  await page.keyboard.press('Enter');
  await until('the question on the server', () => mock.requests.length > before);
}
/** The last answer once the app has finished it. */
export async function answer() {
  await button('Wyślij').waitFor({ timeout: 30_000 });
  return page.locator('.msg-assistant .msg-content').last();
}

export async function cleanUp() {
  await stop();
  mock?.close();
  await sleep(500); // WebView2 lets go of its files a moment later
  rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
