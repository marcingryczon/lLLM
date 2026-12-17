// Smoke test of the built app: `npm run app:build`, then `npm run test:app` (Windows).
//
// It starts a copy of lLLM.exe from a temporary folder — so with its own settings, database and
// browser data, apart from the installed app — against a stand-in model server, and clicks through
// what unit tests cannot see: the real window, the content security policy, the bridge to Rust,
// files on the disk and a restart. A failed step leaves a screenshot in `target/smoke`.
import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { startMock } from './mock-server.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const EXE = path.join(ROOT, 'src-tauri', 'target', 'release', 'lLLM.exe');
const SHOTS = path.join(ROOT, 'src-tauri', 'target', 'smoke');
const only = process.argv[2]; // part of a step's name: runs just the matching ones

if (process.platform !== 'win32') {
  console.log('The smoke test drives WebView2, so it runs on Windows only.');
  process.exit(0);
}
if (!existsSync(EXE)) {
  console.error('No built app. Run first: npm run app:build');
  process.exit(1);
}
const { chromium } = createRequire(path.join(ROOT, 'frontend', 'package.json'))('playwright-core');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function check(ok, what) {
  if (!ok) throw new Error(what);
}
async function until(what, test, ms = 15_000) {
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

// --- everything lives in one temporary folder ------------------------------------------------
const home = mkdtempSync(path.join(tmpdir(), 'lllm-smoke-'));
const appDir = path.join(home, 'app');
const project = path.join(home, 'sklep');
mkdirSync(appDir);
mkdirSync(project);
mkdirSync(SHOTS, { recursive: true });
copyFileSync(EXE, path.join(appDir, 'lLLM.exe'));
const mock = await startMock();
writeFileSync(
  path.join(appDir, 'config.json'),
  JSON.stringify({
    apiBase: `${mock.url}/v1`,
    apiKey: '',
    model: 'mock-a',
    language: 'pl',
    agentEnabled: true,
    tray: false,
    quickAskShortcut: '',
    updateCheck: false,
    notifications: false,
    speechUrl: mock.url,
  }),
);
writeFileSync(path.join(project, 'kalkulator.js'), 'exports.dodaj = (a, b) => {\n  return a - b;\n};\n');
writeFileSync(
  path.join(project, 'sprawdz.js'),
  "const ok = require('./kalkulator.js').dodaj(2, 3) === 5;\nconsole.log(ok ? 'OK' : 'BLAD: 2 + 3 to nie 5');\nprocess.exit(ok ? 0 : 1);\n",
);
const git = (...args) => spawnSync('git', ['-C', project, ...args], { encoding: 'utf8' });
const hasGit = git('init', '-q', '-b', 'main').status === 0;
if (hasGit) {
  git('config', 'user.email', 'smoke@example.com');
  git('config', 'user.name', 'Smoke');
  git('add', '-A');
  git('commit', '-qm', 'start');
}

// --- the app -----------------------------------------------------------------------------------
let app, browser, page;
let problems = [];

async function start() {
  const port = await freePort();
  app = spawn(path.join(appDir, 'lLLM.exe'), {
    cwd: appDir,
    env: {
      ...process.env,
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

async function stop() {
  await browser?.close().catch(() => {});
  if (!app || app.exitCode !== null) return;
  const ended = new Promise((r) => app.once('exit', r));
  // Only our own copy and what it started.
  spawnSync('taskkill', ['/PID', String(app.pid), '/T', '/F']);
  await ended;
}

const invoke = (command, args = {}) =>
  page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [command, args]);
const button = (name, scope = page) => scope.getByRole('button', { name }).first();
const asked = (tag) => mock.requests.filter((r) => r.question?.includes(tag) && !r.title);

async function ask(text) {
  await page.locator('.chat-composer textarea').fill(text);
  const before = mock.requests.length;
  await page.keyboard.press('Enter');
  await until('the question on the server', () => mock.requests.length > before);
}
/** The last answer once the app has finished it. */
async function answer() {
  await button('Wyślij').waitFor({ timeout: 30_000 });
  return page.locator('.msg-assistant .msg-content').last();
}
async function newChat(folder) {
  await page.keyboard.press('Control+n');
  await until('an empty chat', async () => (await page.locator('.msg').count()) === 0);
  if (!folder) return;
  // The folder dialog is the system's own window: the folder is set through the bridge instead.
  const session = await invoke('create_session', { title: 'Projekt' });
  await invoke('set_session_folders', { sessionId: session.id, dirs: [folder] });
  await page.reload();
  await page.locator('.chat-composer textarea').waitFor();
  await page.locator('app-sessions .title', { hasText: 'Projekt' }).first().click();
  await until('the project chip', async () => (await page.locator('.composer-context').innerText()).includes('sklep'));
}

const STEPS = {
  'the window is styled and connected': async () => {
    const card = page.locator('.chat-composer');
    const radius = await card.evaluate((el) => getComputedStyle(el).borderRadius);
    check(radius !== '0px', 'component styles do not apply (content security policy?)');
    await until('a connection', async () => (await page.locator('.app-bar').innerText()).includes('mock-a'));
  },

  'an answer: code colours, formulas, a table, the title': async () => {
    await ask('#format Policz sumę');
    const a = await answer();
    check((await a.locator('pre [class*="hljs-"]').count()) > 2, 'the code has no colours');
    const colours = await a
      .locator('pre [class*="hljs-"]')
      .evaluateAll((all) => new Set(all.map((e) => getComputedStyle(e).color)).size);
    check(colours > 1, 'all code has one colour');
    check((await a.locator('math').count()) === 2, 'formulas are not drawn');
    check((await a.locator('td').count()) === 2, 'no table');
    await page.locator('app-sessions .title', { hasText: 'Rozmowa próbna' }).first().waitFor();
  },

  'hostile HTML in an answer does nothing': async () => {
    await ask('#xss');
    const a = await answer();
    check((await a.innerText()).includes('Koniec.'), 'no answer');
    await sleep(300);
    check((await page.evaluate(() => window.__xss)) === undefined, 'a script from the answer ran');
    check((await a.locator('iframe, script, [onerror], [ontoggle]').count()) === 0, 'it was not cleaned');
  },

  'a stopped answer keeps its text': async () => {
    await ask('#slow');
    await until('some text', async () => (await page.locator('.live-block').allInnerTexts()).join('').includes('słowo'));
    await page.keyboard.press('Escape');
    const a = await answer();
    check((await a.innerText()).includes('słowo'), 'the text is gone');
  },

  'a server error is shown and the app goes on': async () => {
    await ask('#error');
    await page.locator('app-error-banner', { hasText: 'model się przewrócił' }).waitFor();
    problems = problems.filter((p) => !p.includes('500'));
    await ask('Czy działasz?');
    await until('the next answer', async () => asked('Czy działasz?').length > 0);
    check((await (await answer()).innerText()).includes('Czy działasz?'), 'no answer after the error');
  },

  'the page preview runs apart from the app': async () => {
    await ask('#page');
    await button('Podgląd', await answer()).click();
    const frame = await until('the preview', () => page.frames().find((f) => f.url().includes('artifact.localhost')));
    await until('its script', () => frame.evaluate(() => document.body?.dataset.ran === 'tak').catch(() => false));
    // WebView2 puts Tauri's scripts into every frame; what matters is that no call gets through,
    // also one whose answer would be lost on the way back.
    const answered = await frame.evaluate(async () => {
      const call = Promise.resolve()
        .then(() => window.__TAURI_INTERNALS__?.invoke('create_session', { title: 'Z podglądu' }))
        .then(Boolean, () => false);
      return Promise.race([call, new Promise((r) => setTimeout(() => r(false), 1500))]);
    });
    const titles = (await invoke('list_sessions')).map((x) => x.title);
    check(!answered && !titles.includes('Z podglądu'), 'the preview can give the app commands');
    // The refusals above and Tauri's script missing its data in the frame.
    problems = problems.filter((p) => !/Content Security Policy|reading 'plugins'/.test(p));
    await page.keyboard.press('Escape');
  },

  'the agent edits a file after consent and the project check sends it back': async () => {
    await invoke('set_project_check', { dir: project, command: 'node sprawdz.js', enabled: true });
    await newChat(project);
    await ask('#fix Popraw dodawanie');
    for (let i = 0; i < 2; i++) {
      const before = readFileSync(path.join(project, 'kalkulator.js'), 'utf8');
      await button(/^Zezwól$/).click();
      await until('the edit', () => readFileSync(path.join(project, 'kalkulator.js'), 'utf8') !== before);
    }
    check((await (await answer()).innerText()).includes('Poprawione.'), 'no final answer');
    check(readFileSync(path.join(project, 'kalkulator.js'), 'utf8').includes('a + b'), 'the file is not fixed');
    check(asked('#fix').at(-1).all.includes('check_project'), 'the check did not run');
    await page.locator('.file-strip').waitFor();
  },

  'a long document goes as matching fragments': async () => {
    await newChat();
    const filler = (n) => `Rozdział ${n}. ${'Zwykłe zdanie o niczym szczególnym w tej sprawie. '.repeat(20)}\n\n`;
    const pages = Array.from({ length: 200 }, (_, n) => filler(n));
    pages[137] = 'Okres wypowiedzenia umowy najmu lokalu wynosi siedemnaście tygodni.\n\n';
    const file = { name: 'umowa.txt', mimeType: 'text/plain', buffer: Buffer.from(pages.join('')) };
    await page.locator('input[type=file]').setInputFiles(file);
    await page.getByText(/za długi w całości/).first().waitFor();
    await ask('Jaki jest okres wypowiedzenia najmu?');
    await answer();
    const sent = await until('the question', () => asked('okres wypowiedzenia')[0]);
    check(sent.all.includes('siedemnaście tygodni'), 'the right fragment is missing');
    check(sent.all.length < 80_000, `too much was sent: ${sent.all.length}`);
    await page.getByText(/Fragmenty z: umowa\.txt/).waitFor();
  },

  'dictation puts the words in the field': async () => {
    await newChat();
    await button('Dyktuj').click();
    await button('Zakończ dyktowanie').waitFor();
    await sleep(700);
    await button('Zakończ dyktowanie').click();
    const field = page.locator('.chat-composer textarea');
    await until('the text', async () => (await field.inputValue()).includes('tekst z mikrofonu'));
    const sent = mock.requests.find((r) => r.url.endsWith('/audio/transcriptions'));
    check(sent.wav && sent.size > 10_000, 'the recording is not a WAV file');
    await field.fill('');
  },

  'a chat gets its own copy of the project and gives it back': async () => {
    if (!hasGit) return 'skipped: no git';
    git('commit', '-qam', 'poprawka');
    await newChat(project);
    await button(/^Gałąź git/).click();
    await button(/Osobna kopia/).click();
    await page.getByRole('textbox', { name: /gałąź/i }).fill('proba');
    await button('Utwórz kopię').click();
    await button('Gałąź git: proba').waitFor();
    const copy = path.join(home, 'sklep-worktrees', 'sklep-proba');
    check(existsSync(path.join(copy, 'kalkulator.js')), 'no copy on the disk');
    await button('Gałąź git: proba').click();
    await button('Usuń kopię').click();
    await button('Gałąź git: main').waitFor();
    check(!existsSync(copy), 'the copy is still there');
    await page.keyboard.press('Escape');
  },

  'a scheduled task runs in its own chat, read-only': async () => {
    await page.keyboard.press('Control+,');
    await page.getByRole('tab', { name: 'Zadania' }).click();
    await page.getByRole('textbox', { name: 'Nazwa' }).fill('Przegląd');
    await page.getByRole('textbox', { name: /Co model ma zrobić/ }).fill('Wypisz nowości');
    await button('Zapisz').click();
    await button('Uruchom teraz').click();
    await button('Otwórz ostatnią rozmowę').waitFor();
    const run = await until('the run', () => asked('Wypisz nowości')[0]);
    const tools = run.ask.tools.map((t) => t.function.name);
    check(!tools.includes('write_file') && tools.includes('read_file'), `tools: ${tools}`);
    await button('Otwórz ostatnią rozmowę').click();
    check((await (await answer()).innerText()).includes('Wypisz nowości'), 'no answer in the chat');
  },

  'every settings section opens': async () => {
    await page.keyboard.press('Control+,');
    const tabs = page.getByRole('dialog', { name: 'Ustawienia' }).getByRole('tab');
    await tabs.first().waitFor();
    const count = await tabs.count();
    check(count >= 16, `only ${count} sections`);
    for (let i = 0; i < count; i++) {
      await tabs.nth(i).click();
      await sleep(150);
    }
    await page.keyboard.press('Escape');
  },

  'chats are there after a restart': async () => {
    const before = (await invoke('list_sessions')).length;
    await stop();
    await start();
    check((await invoke('list_sessions')).length === before && before > 0, 'chats were lost');
    await page.locator('app-sessions .title', { hasText: 'Przegląd' }).first().waitFor();
  },
};

let failed = 0;
try {
  await start();
  for (const [name, step] of Object.entries(STEPS)) {
    if (only && !name.includes(only)) continue;
    problems = [];
    const began = Date.now();
    try {
      const note = await step();
      check(problems.length === 0, problems.join('\n    '));
      console.log(`  ok    ${name}${note ? ` (${note})` : ''} · ${((Date.now() - began) / 1000).toFixed(1)} s`);
    } catch (e) {
      failed++;
      const shot = path.join(SHOTS, `${name.replace(/[^a-z]+/gi, '-').slice(0, 50)}.png`);
      await page.screenshot({ path: shot }).catch(() => {});
      console.log(`  FAIL  ${name}\n    ${String(e.message).split('\n').slice(0, 8).join('\n    ')}\n    ${shot}`);
      await page.keyboard.press('Escape').catch(() => {});
      await page.keyboard.press('Escape').catch(() => {});
    }
  }
} finally {
  await stop();
  mock.close();
  await sleep(500); // WebView2 lets go of its files a moment later
  rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
console.log(failed ? `${failed} failed` : 'The app works.');
process.exit(failed ? 1 : 0);
