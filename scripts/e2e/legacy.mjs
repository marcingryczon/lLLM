// Plan 1.6.5, stage 0, in the real window: a build started from a crate's target folder keeps its
// data in %LOCALAPPDATA%\lLLM-dev, and data an older build left in target\release is offered for
// import, copied after a restart and shown — the old folder left as it was.
// Everything happens in a temporary folder: a made-up crate (Cargo.toml + target\release\lLLM.exe)
// and a made-up %LOCALAPPDATA%. Run after `npm run app:build`: node scripts/e2e/legacy.mjs
import { spawn, spawnSync } from 'node:child_process';
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { createServer } from 'node:net';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { startMock } from './mock-server.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const EXE = path.join(ROOT, 'src-tauri', 'target', 'release', 'lLLM.exe');
if (process.platform !== 'win32') process.exit(0);
const { chromium } = createRequire(path.join(ROOT, 'frontend', 'package.json'))('playwright-core');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const check = (ok, what) => {
  if (!ok) throw new Error(what);
};
async function until(what, test, ms = 20_000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await test().catch(() => null);
    if (v) return v;
    if (Date.now() > end) throw new Error(`waited too long for: ${what}`);
    await sleep(150);
  }
}
const freePort = () =>
  new Promise((done) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const { port } = s.address();
      s.close(() => done(port));
    });
  });

const home = mkdtempSync(path.join(tmpdir(), 'lllm-legacy-'));
const crate = path.join(home, 'crate');
const release = path.join(crate, 'target', 'release');
const local = path.join(home, 'local');
const exe = path.join(release, 'lLLM.exe');
const devData = path.join(local, 'lLLM-dev');
mkdirSync(release, { recursive: true });
mkdirSync(local);
writeFileSync(path.join(crate, 'Cargo.toml'), '[package]\nname = "x"\n');
copyFileSync(EXE, exe);

const mock = await startMock({});
writeFileSync(
  path.join(release, 'config.json'),
  JSON.stringify({
    apiBase: `${mock.url}/v1`,
    model: 'mock-a',
    language: 'pl',
    agentEnabled: false,
    memoryEnabled: false,
    autoTitle: false,
    tray: false,
    quickAskShortcut: '',
    updateCheck: false,
    notifications: false,
  }),
);

let browser, page;
async function open(env) {
  const port = await freePort();
  const child = spawn(exe, {
    cwd: release,
    env: {
      ...env,
      LOCALAPPDATA: local,
      WEBVIEW2_USER_DATA_FOLDER: path.join(home, 'webview'),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    },
  });
  await connect(port);
  return { child, port };
}
async function connect(port) {
  browser = await until('the window', () => chromium.connectOverCDP(`http://127.0.0.1:${port}`));
  page = await until('the page', async () =>
    browser
      .contexts()
      .flatMap((c) => c.pages())
      .find((p) => p.url().includes('tauri.localhost')),
  );
  await page.locator('.chat-composer textarea').waitFor({ timeout: 20_000 });
}
const invoke = (c, a = {}) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [c, a]);
/** Ends every copy of our exe (never another program). */
function killOurs() {
  const ps = `Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq '${exe.replace(/'/g, "''")}' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }`;
  spawnSync('powershell', ['-NoProfile', '-Command', ps]);
}
const env = { ...process.env };
delete env.LLLM_DATA_DIR;

try {
  // 1. What an older build did: data next to the exe in target\release (forced the old way).
  await open({ ...env, LLLM_DATA_DIR: release });
  for (const title of ['Stara rozmowa A', 'Stara rozmowa B']) {
    const s = await invoke('create_session', { title });
    await invoke('chat_stream', { req: { sessionId: s.id, model: 'mock-a', message: `pytanie ${title}` } });
  }
  await until('both answers stored', async () => {
    const all = await invoke('list_sessions');
    const counts = await Promise.all(all.map((s) => invoke('get_messages', { sessionId: s.id })));
    return counts.every((m) => m.length >= 2);
  });
  await invoke('create_memory', { title: 'Stara notatka', content: 'z target' });
  await browser.close();
  killOurs();
  await sleep(800);
  const oldDb = statSync(path.join(release, 'lLLM.db'));
  check(!existsSync(devData), 'lLLM-dev made before the new rule ran');

  // 2. The same build now: data in lLLM-dev, and the older data is offered.
  const { port } = await open(env);
  check(existsSync(path.join(devData, 'lLLM.lock')), `no lock in ${devData}`);
  const dialog = page.getByRole('dialog');
  await dialog.waitFor({ timeout: 15_000 });
  const text = await dialog.innerText();
  check(text.includes(release) && text.includes('2 rozmowy'), `question: ${text}`);
  check((await invoke('list_sessions')).length === 0, 'the new folder already shows chats');
  console.log('  ok    the older data is offered, the new folder starts empty');

  // 3. Importuj: the app restarts itself (same debugging port) and shows the imported data.
  await page.getByRole('button', { name: 'Importuj' }).click();
  await browser.close().catch(() => {});
  await sleep(1500);
  // The new process inherited the environment, so the same debugging port.
  await connect(port);
  const sessions = await until('imported chats', async () => {
    const all = await invoke('list_sessions');
    return all.length === 2 ? all : null;
  });
  let messages = 0;
  for (const s of sessions) messages += (await invoke('get_messages', { sessionId: s.id })).length;
  check(messages >= 4, `only ${messages} messages`);
  const notes = await invoke('list_memories');
  check(notes.some((n) => n.title === 'Stara notatka'), 'the note is missing');
  const banner = await page.getByRole('alert').first().innerText();
  check(banner.includes('Zaimportowano 2 rozmowy'), `notice: ${banner}`);
  check(existsSync(path.join(devData, 'lLLM.db')), 'no database in lLLM-dev');
  const after = statSync(path.join(release, 'lLLM.db'));
  check(after.size === oldDb.size && after.mtimeMs === oldDb.mtimeMs, 'the old database changed');
  check(readFileSync(path.join(release, 'config.json'), 'utf8').includes('mock-a'), 'old settings changed');
  check(existsSync(path.join(release, 'memory')), 'old notes gone');
  check((await page.getByRole('dialog').count()) === 0, 'asked again after the import');
  console.log(`  ok    after the restart: 2 chats, ${messages} messages, the note; the old folder untouched`);
  console.log('Stage 0 works in the window.');

  // 4. Plan C4: a ZIP copy, a chat made after it, then „Przywróć z kopii” — the app restarts on
  //    the copy, the database before is kept aside and the copy's scheduled task waits.
  await invoke('save_scheduled_task', {
    task: { id: '', name: 'Przegląd', prompt: 'x', days: [1], time: '03:00', everyHours: 0, folder: null, readOnly: true, enabled: true },
  });
  check((await invoke('scheduled_tasks')).some((t) => t.enabled), 'the task is not on');
  const info = await invoke('backup_now');
  const zip = path.join(info.dir, readdirSync(info.dir).find((f) => f.endsWith('.zip')));
  await invoke('create_session', { title: 'Po kopii' });
  check((await invoke('list_sessions')).length === 3, 'no chat after the copy');
  const seen = await invoke('inspect_backup_copy', { path: zip });
  check(seen.sessions === 2, `the copy shows ${seen.sessions} chats`);
  await invoke('restore_backup_copy', { path: zip }).catch(() => {}); // the window closes meanwhile
  await browser.close().catch(() => {});
  await sleep(1500);
  await connect(port);
  await until('the restored chats', async () => (await invoke('list_sessions')).length === 2);
  const restored = await page.getByRole('alert').first().innerText();
  check(restored.includes('Przywrócono kopię: 2 rozmowy'), `notice: ${restored}`);
  check(
    readdirSync(devData).some((f) => f.startsWith('lLLM.db.before-restore-')),
    'the database before is not kept aside',
  );
  const tasks = await invoke('scheduled_tasks');
  check(tasks.length === 1 && !tasks[0].enabled, `restored tasks: ${JSON.stringify(tasks)}`);
  console.log(`  ok    a ZIP copy restored after a restart; the database before kept aside, ${tasks.length} task(s) paused`);
} catch (e) {
  console.error('  FAIL ', e.message);
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  killOurs();
  mock.close();
  await sleep(800);
  rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
