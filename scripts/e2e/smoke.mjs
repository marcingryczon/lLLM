// Smoke test of the built app: `npm run app:build`, then `npm run test:app` (Windows).
//
// It clicks through what unit tests cannot see: the real window, the content security policy, the
// bridge to Rust, files on the disk and a restart. A failed step leaves a screenshot in
// `src-tauri/target/smoke`. `npm run test:app -- <part of a step's name>` runs the matching steps.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import {
  ROOT,
  answer,
  appDir,
  ask,
  asked,
  button,
  check,
  cleanUp,
  home,
  invoke,
  mock,
  page,
  prepare,
  problems,
  sleep,
  start,
  stop,
  until,
} from './app.mjs';
import { startMock } from './mock-server.mjs';

const SHOTS = path.join(ROOT, 'src-tauri', 'target', 'smoke');
const only = process.argv[2];
const project = path.join(home, 'sklep');
mkdirSync(project);
mkdirSync(SHOTS, { recursive: true });
writeFileSync(
  path.join(project, 'kalkulator.js'),
  'exports.dodaj = (a, b) => {\n  return a - b;\n};\n',
);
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

/** Forgives the errors a step causes on purpose. */
function expected(pattern) {
  const rest = problems.filter((p) => !pattern.test(p));
  problems.splice(0, problems.length, ...rest);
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
  await until('the project chip', async () =>
    (await page.locator('.composer-context').innerText()).includes('sklep'),
  );
}

const STEPS = {
  'the window is styled and connected': async () => {
    const card = page.locator('.chat-composer');
    const radius = await card.evaluate((el) => getComputedStyle(el).borderRadius);
    check(radius !== '0px', 'component styles do not apply (content security policy?)');
    // The window starts hidden and is shown once the app has drawn (no white flash at start).
    await until('the window shown', () => page.evaluate(() => document.visibilityState === 'visible'));
    await until('a connection', async () =>
      (await page.locator('.app-bar').innerText()).includes('mock-a'),
    );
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
    check(
      (await a.locator('iframe, script, [onerror], [ontoggle]').count()) === 0,
      'it was not cleaned',
    );
  },

  'a stopped answer keeps its text': async () => {
    await ask('#slow');
    await until('some text', async () =>
      (await page.locator('.live-block').allInnerTexts()).join('').includes('słowo'),
    );
    await page.keyboard.press('Escape');
    const a = await answer();
    check((await a.innerText()).includes('słowo'), 'the text is gone');
  },

  '„Wyślij teraz” stops the agent and sends the queued message with its file at once': async () => {
    await newChat();
    await ask('#slow Długa praca');
    await until('some text', async () =>
      (await page.locator('.live-block').allInnerTexts()).join('').includes('słowo'),
    );
    const note = { name: 'notatka.txt', mimeType: 'text/plain', buffer: Buffer.from('Kod: 4471') };
    await page.locator('input[type=file]').setInputFiles(note);
    await page.locator('.composer-files').getByText('notatka.txt').waitFor();
    await page.locator('.chat-composer textarea').fill('Pilne: co jest w notatce?');
    await page.keyboard.press('Enter');
    const began = Date.now();
    await button('Wyślij teraz').click();
    const sent = await until('the message at the server', () => asked('Pilne: co jest')[0], 5000);
    check(sent.all.includes('Kod: 4471'), 'the file did not go with it');
    check(Date.now() - began < 3000, `it waited ${Date.now() - began} ms for the reply to end`);
    await answer();
    check((await page.locator('.queue').count()) === 0, 'the queue is not empty');
  },

  'a server error is shown and the app goes on': async () => {
    await ask('#error');
    await page.locator('app-error-banner', { hasText: 'model się przewrócił' }).waitFor();
    expected(/500/);
    await ask('Czy działasz?');
    await until('the next answer', async () => asked('Czy działasz?').length > 0);
    check(
      (await (await answer()).innerText()).includes('Czy działasz?'),
      'no answer after the error',
    );
  },

  '„Ponów” that fails keeps the previous answer, also after a restart': async () => {
    await newChat();
    await ask('Pytanie do ponowienia');
    await until('the answer', async () =>
      (await (await answer()).innerText()).includes('Pytanie do ponowienia'),
    );
    mock.down = true;
    try {
      await button('Ponów odpowiedź').click({ force: true });
      await page.locator('app-error-banner', { hasText: 'serwer przeciążony' }).waitFor();
      expected(/503/);
      await until('the previous answer back', async () =>
        (await (await answer()).innerText()).includes('Pytanie do ponowienia'),
      );
      check((await page.getByText(/^0\/\d/).count()) === 0, 'a version 0/N is shown');
    } finally {
      mock.down = false;
    }
    const [chat] = (await invoke('list_sessions')).sort((a, b) => b.updatedAt - a.updatedAt);
    await invoke('rename_session', { id: chat.id, title: 'Ponowienie' });
    await stop();
    await start();
    await page.locator('app-sessions .title', { hasText: 'Ponowienie' }).first().click();
    await until('the answer after a restart', async () =>
      (await (await answer()).innerText()).includes('Pytanie do ponowienia'),
    );
  },

  'a plain chat: „Rozgałęź” right after the answer, Stop while the question is prepared sends nothing':
    async () => {
      const before = await invoke('get_config');
      await invoke('set_config', { patch: { agentEnabled: false, webSearch: false, memoryEnabled: false } });
      try {
        await newChat();
        await ask('Zwykły czat do rozgałęzienia');
        await until('the answer', async () =>
          (await (await answer()).innerText()).includes('Zwykły czat do rozgałęzienia'),
        );
        const count = (await invoke('list_sessions')).length;
        await (await answer()).hover();
        await button(/Rozgałęź rozmowę/).click({ force: true });
        await until('the branch', async () => (await invoke('list_sessions')).length === count + 1);
        check(!/is not in session/.test(await page.locator('body').innerText()), 'the branch failed');

        // A model whose context is not known yet: the question waits for the model list.
        const chat = await invoke('create_session', { title: 'Wstrzymane' });
        let release = () => {};
        mock.holdModels = new Promise((r) => (release = r));
        const sending = invoke('chat_stream', {
          req: { sessionId: chat.id, model: 'mock-nieznany', message: 'Wstrzymane pytanie' },
        });
        await until('the model list asked for', () => mock.modelsWaiting > 0);
        check(await invoke('cancel_chat', { sessionId: chat.id }), 'Stop found nothing running');
        const ended = await Promise.race([sending.then(() => true), sleep(3000).then(() => false)]);
        mock.holdModels = null;
        release();
        check(ended, 'Stop waited for the server');
        await sleep(300);
        check(asked('Wstrzymane pytanie').length === 0, 'a stopped question still reached the model');
      } finally {
        mock.holdModels = null;
        await invoke('set_config', {
          patch: {
            agentEnabled: before.agentEnabled,
            webSearch: before.webSearch,
            memoryEnabled: before.memoryEnabled,
          },
        });
      }
    },

  'a late model list of the server used before does not replace the new one': async () => {
    const before = await invoke('get_config');
    const other = await startMock({ models: [{ id: 'model-b', max_model_len: 16384 }] });
    let release = () => {};
    try {
      mock.holdModels = new Promise((r) => (release = r));
      const fromA = invoke('refresh_models').then(
        () => 'saved',
        (e) => String(e),
      );
      await until('the old server asked', () => mock.modelsWaiting > 0);
      await invoke('set_config', { patch: { apiBase: `${other.url}/v1`, model: 'model-b' } });
      const listB = await invoke('refresh_models');
      check(JSON.stringify(listB) === '["model-b"]', `the new server's list: ${listB}`);
      mock.holdModels = null;
      release();
      check((await fromA) !== 'saved', 'the late list was taken as the current one');
      const now = await invoke('get_config');
      check(now.apiBase === `${other.url}/v1`, 'the connection moved back');
      check(JSON.stringify(now.models) === '["model-b"]', `the late list was saved: ${now.models}`);
    } finally {
      mock.holdModels = null;
      release();
      await invoke('set_config', { patch: { apiBase: before.apiBase, model: before.model } });
      await invoke('refresh_models').catch(() => {});
      other.close();
    }
  },

  'a server that refuses stream_options or answers plain JSON still gives the reply': async () => {
    try {
      mock.refuseStreamOptions = true;
      await newChat();
      const before = mock.requests.length;
      await ask('Pytanie bez statystyk');
      await (await answer()).getByText('Odpowiedź: Pytanie bez statystyk').waitFor();
      const asked = mock.requests.slice(before).filter((r) => !r.title);
      check(asked.length === 2, `asked ${asked.length} times instead of twice`);
      check(!!asked[0].ask.stream_options && !asked[1].ask.stream_options, 'not asked again without it');
      const next = mock.requests.length;
      await ask('Drugie pytanie bez statystyk');
      await (await answer()).getByText('Odpowiedź: Drugie pytanie').waitFor();
      const again = mock.requests.slice(next).filter((r) => !r.title);
      check(again.length === 1 && !again[0].ask.stream_options, 'the refusal was not remembered for this server and model');
      mock.refuseStreamOptions = false;
      mock.plainJson = true;
      await ask('Pytanie bez strumienia');
      await (await answer()).getByText('Odpowiedź: Pytanie bez strumienia').waitFor();
      check((await page.locator('app-error-banner').count()) === 0, 'an error banner after a plain JSON reply');
    } finally {
      mock.refuseStreamOptions = false;
      mock.plainJson = false;
    }
  },

  'a chat stays on the server of its profile when another profile is switched on': async () => {
    const before = await invoke('get_config');
    const other = await startMock({ models: [{ id: 'model-b', max_model_len: 16384 }] });
    const toServer = (server) => (q) => server.requests.filter((r) => !r.title && r.question.includes(q)).length;
    try {
      const saved = await invoke('set_config', {
        patch: {
          profiles: [
            { name: 'Serwer A', apiBase: before.apiBase, apiKey: before.apiKey, model: before.model },
            { name: 'Serwer B', apiBase: `${other.url}/v1`, apiKey: '', model: 'model-b' },
          ],
        },
      });
      const [a] = saved.profiles;
      check(saved.profiles.every((p) => p.id), 'profiles got no ids');
      await newChat();
      await ask('Pytanie na serwerze A');
      await answer();
      const chat = (await invoke('list_sessions')).sort((x, y) => y.updatedAt - x.updatedAt)[0];
      check(chat.profile === a.id, `the chat took profile ${chat.profile}, not A`);
      await invoke('set_config', { patch: { apiBase: `${other.url}/v1`, apiKey: '', model: 'model-b' } });
      await ask('Dalej na serwerze A');
      await answer();
      check(toServer(mock)('Dalej na serwerze A') === 1, 'the chat left its server');
      check(toServer(other)('Dalej na serwerze A') === 0, 'the chat went to the active profile');
      await newChat();
      // ask() waits for the first server; this question has to reach the other one.
      await page.locator('.chat-composer textarea').fill('Nowa rozmowa na serwerze B');
      await page.keyboard.press('Enter');
      await until('the question on server B', () => toServer(other)('Nowa rozmowa na serwerze B') === 1);
      await answer();
      check(toServer(mock)('Nowa rozmowa na serwerze B') === 0, 'a new chat went to the profile of the chat before');
    } finally {
      await invoke('set_config', {
        patch: { profiles: before.profiles, apiBase: before.apiBase, apiKey: before.apiKey, model: before.model },
      });
      other.close();
    }
  },

  'a server without tools: memory notes stay without promises, the agent says what to do': async () => {
    const before = await invoke('get_config');
    const system = (r) => (r.ask.messages.find((m) => m.role === 'system')?.content ?? '').toString();
    try {
      mock.refuseTools = true;
      await invoke('set_config', { patch: { agentEnabled: false, webSearch: false, memoryEnabled: true } });
      await page.reload(); // the chat reads the modes from the settings
      await page.locator('.chat-composer textarea').waitFor();
      await newChat();
      await ask('Pytanie tylko z pamięcią');
      await (await answer()).getByText('Odpowiedź: Pytanie tylko z pamięcią').waitFor();
      const next = mock.requests.length;
      await ask('Drugie pytanie tylko z pamięcią');
      await (await answer()).getByText('Odpowiedź: Drugie pytanie').waitFor();
      const second = mock.requests.slice(next).filter((r) => !r.title);
      check(second.length === 1 && !second[0].ask.tools, 'tools were offered again');
      check(!/remember/.test(system(second[0])), 'the prompt still promises remember');

      await invoke('set_config', { patch: { agentEnabled: true } });
      await page.reload();
      await page.locator('.chat-composer textarea').waitFor();
      await newChat();
      await ask('Pytanie do agenta bez narzędzi');
      await page.locator('app-error-banner', { hasText: 'nie przyjmuje narzędzi' }).waitFor();
    } finally {
      mock.refuseTools = false;
      await invoke('set_config', {
        patch: { agentEnabled: before.agentEnabled, webSearch: before.webSearch, memoryEnabled: before.memoryEnabled },
      });
      await page.reload();
      await page.locator('.chat-composer textarea').waitFor();
    }
  },

  'closing a pane keeps its reply and its queue': async () => {
    await newChat();
    await ask('Pierwsza rozmowa');
    await answer();
    await newChat();
    await ask('Druga rozmowa');
    await answer();
    const [, first] = (await invoke('list_sessions')).sort((a, b) => b.updatedAt - a.updatedAt);
    await invoke('rename_session', { id: first.id, title: 'Panel do zamknięcia' });
    await page.reload(); // the sidebar reads the new title
    await page.locator('.chat-composer textarea').waitFor();
    const row = page.locator('app-sessions .title', { hasText: 'Panel do zamknięcia' }).first();
    await row.click({ modifiers: ['Control'] });
    const pane = page.locator('.pane').filter({ hasText: 'Pierwsza rozmowa' }).first();
    await pane.locator('.pane-close').waitFor();
    const box = pane.locator('.chat-composer textarea');
    await box.fill('#slow');
    await box.press('Enter');
    await until('the slow answer', async () =>
      (await pane.locator('.live-block').allInnerTexts()).join('').includes('słowo'),
    );
    await box.fill('kolejka-po-zamknięciu');
    await box.press('Enter');
    await pane.getByText('kolejka-po-zamknięciu').waitFor();
    await pane.locator('.pane-close').click();
    await row.click();
    const stopButton = page.getByRole('button', { name: 'Zatrzymaj', exact: true });
    await until('Stop of the reply that goes on', async () => (await stopButton.count()) > 0);
    await until('the queued text back in the composer', async () =>
      (await page.locator('.chat-composer textarea').inputValue()).includes('kolejka-po-zamknięciu'),
    );
    await stopButton.first().click();
    await until('the reply stopped', async () => (await stopButton.count()) === 0, 30_000);
    check(asked('kolejka-po-zamknięciu').length === 0, 'the queue went out after the pane closed');
  },

  'the page preview runs apart from the app': async () => {
    await ask('#page');
    await button('Podgląd', await answer()).click();
    const frame = await until('the preview', () =>
      page.frames().find((f) => f.url().includes('artifact.localhost')),
    );
    await until('its script', () =>
      frame.evaluate(() => document.body?.dataset.ran === 'tak').catch(() => false),
    );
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
    expected(/Content Security Policy|reading 'plugins'/);
    await page.keyboard.press('Escape');
  },

  'the agent edits a file after consent and the project check sends it back': async () => {
    await invoke('set_project_check', { dir: project, command: 'node sprawdz.js', enabled: true });
    await newChat(project);
    await ask('#fix Popraw dodawanie');
    for (let i = 0; i < 2; i++) {
      const before = readFileSync(path.join(project, 'kalkulator.js'), 'utf8');
      await button(/^Zezwól$/).click();
      await until(
        'the edit',
        () => readFileSync(path.join(project, 'kalkulator.js'), 'utf8') !== before,
      );
    }
    check((await (await answer()).innerText()).includes('Poprawione.'), 'no final answer');
    check(
      readFileSync(path.join(project, 'kalkulator.js'), 'utf8').includes('a + b'),
      'the file is not fixed',
    );
    check(asked('#fix').at(-1).all.includes('check_project'), 'the check did not run');
    await page.locator('.file-strip').waitFor();
  },

  'undoing the agent keeps what the user changed after it unless told otherwise': async () => {
    const file = path.join(project, 'kalkulator.js');
    const fixed = readFileSync(file, 'utf8');
    const mine = fixed + '// moja zmiana\n';
    writeFileSync(file, mine);
    const copies = () => readdirSync(project).filter((f) => f.includes('.lllm-copy-'));
    try {
      await button('Cofnij zmiany plików (1)').click();
      await button('Przywróć pliki').click();
      const dialog = page.getByRole('dialog', { name: 'Pliki zmienione później' });
      await dialog.waitFor();
      check(readFileSync(file, 'utf8') === mine, 'the later change was taken');
      await button('Anuluj', dialog).click();
      await dialog.waitFor({ state: 'detached' });
      check(readFileSync(file, 'utf8') === mine, 'cancel changed the file');

      await button('Cofnij zmiany plików (1)').click();
      await button('Przywróć pliki').click();
      await button('Cofnij mimo to', dialog).click();
      await until('the undo', () => readFileSync(file, 'utf8').includes('a - b'));
      check(copies().length === 1, 'no copy of the later version');
      check(readFileSync(path.join(project, copies()[0]), 'utf8') === mine, 'the copy is not it');
      await page.getByText(/zachowane jako kopie/).waitFor();
    } finally {
      // The next steps build on the fixed file.
      writeFileSync(file, fixed);
      for (const c of copies()) rmSync(path.join(project, c));
    }
  },

  'an agent reply cut by closing the app comes back with its file change, nothing runs again':
    async () => {
      const file = path.join(project, 'zapisane.txt');
      await newChat(project);
      const [chat] = (await invoke('list_sessions')).sort((a, b) => b.updatedAt - a.updatedAt);
      await invoke('rename_session', { id: chat.id, title: 'Przerwane' });
      await ask('#crash Zapisz plik');
      await button(/^Zezwól$/).click();
      await until('the file', () => existsSync(file));
      await until('the model asked again', () => asked('#crash').length >= 2);
      await stop();
      const calls = asked('#crash').length;
      try {
        await start();
        await page.getByText(/zamknięty w trakcie pracy agenta/).first().waitFor();
        await page.locator('app-sessions .title', { hasText: 'Przerwane' }).first().click();
        await until('the interrupted reply', async () =>
          (await (await answer()).innerText()).includes('Odpowiedź przerwana'),
        );
        await page.locator('.file-strip').waitFor();
        await button('Cofnij zmiany plików (1)').waitFor();
        check(readFileSync(file, 'utf8') === 'z agenta', 'the file changed after the restart');
        await new Promise((r) => setTimeout(r, 1500));
        check(asked('#crash').length === calls, 'the reply was asked for again after the restart');
        const msgs = await invoke('get_messages', { sessionId: chat.id });
        check(
          msgs.some((m) => m.role === 'tool' && m.toolName === 'write_file'),
          'the write step is not in the chat',
        );
      } finally {
        rmSync(file, { force: true });
      }
    },

  '„Mniej narzędzi” sends the core tools only, and the chat keeps it': async () => {
    const tools = (tag) => (asked(tag)[0]?.ask.tools ?? []).map((t) => t.function.name);
    await newChat(project);
    await ask('Pytanie z pełną listą');
    await (await answer()).getByText('Odpowiedź: Pytanie z pełną listą').waitFor();
    check(tools('z pełną listą').includes('git_status'), `full: ${tools('z pełną listą')}`);

    await page.getByRole('button', { name: /^Tryb rozmowy/ }).click();
    const lean = page.getByRole('switch', { name: 'Mniej narzędzi' });
    await lean.click();
    await until('the switch', async () => (await lean.getAttribute('aria-checked')) === 'true');
    await page.keyboard.press('Escape');
    await ask('Pytanie z krótką listą');
    await (await answer()).getByText('Odpowiedź: Pytanie z krótką listą').waitFor();
    const short = tools('z krótką listą');
    check(short.includes('read_file') && short.includes('run_command'), `lean: ${short}`);
    check(!short.some((t) => /^git_|^mcp_|_process/.test(t)), `lean offers too much: ${short}`);
    const [chat] = (await invoke('list_sessions')).sort((a, b) => b.updatedAt - a.updatedAt);
    check(chat.leanTools === true, 'the chat does not keep it');
  },

  'MCP servers: a chat switches them off, the settings switch them off for every chat': async () => {
    const tools = (tag) => (asked(tag)[0]?.ask.tools ?? []).map((t) => t.function.name);
    const mcp = (tag) => tools(tag).filter((t) => t.startsWith('mcp__') && !t.startsWith('mcp__lllm'));
    const menu = async () => {
      await page.getByRole('button', { name: /^Tryb rozmowy/ }).click();
      const row = page.getByRole('button', { name: /^Serwery MCP/ });
      await row.waitFor();
      if ((await row.getAttribute('aria-expanded')) !== 'true') await row.click();
    };
    const closeMenu = () => page.keyboard.press('Escape');
    // The window gives focus back to what opened it a moment later: wait, then go to the field.
    const dialog = page.getByRole('dialog', { name: 'Ustawienia' });
    const closeSettings = async () => {
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'hidden' });
      await page.locator('.chat-composer textarea').click();
    };
    const state = async (name) => page.getByRole('switch', { name }).getAttribute('aria-checked');
    await newChat();
    await ask('Pytanie MCP pierwsze');
    await (await answer()).getByText('Odpowiedź: Pytanie MCP pierwsze').waitFor();
    check(
      ['mcp__alfa__alfa_tool', 'mcp__beta__beta_tool'].every((t) => mcp('MCP pierwsze').includes(t)),
      `both servers on: ${mcp('MCP pierwsze')}`,
    );

    // The chat's menu: beta off, saved with the chat, gone from the next request.
    await menu();
    check((await state('beta')) === 'true', 'beta is not shown as on');
    await page.getByRole('switch', { name: 'beta' }).click();
    await until('the switch', async () => (await state('beta')) === 'false');
    check((await page.getByRole('button', { name: /^Serwery MCP/ }).innerText()).includes('1 z 2'), 'count');
    await closeMenu();
    await ask('Pytanie MCP drugie');
    await (await answer()).getByText('Odpowiedź: Pytanie MCP drugie').waitFor();
    check(mcp('MCP drugie').join() === 'mcp__alfa__alfa_tool', `beta still offered: ${mcp('MCP drugie')}`);
    const [chat] = (await invoke('list_sessions')).sort((a, b) => b.updatedAt - a.updatedAt);
    check(JSON.stringify(chat.mcpOff) === '["m2"]', `the chat does not keep it: ${chat.mcpOff}`);

    // A new chat starts from the last choice and stores it with its first question.
    await newChat();
    await ask('Pytanie MCP trzecie');
    await (await answer()).getByText('Odpowiedź: Pytanie MCP trzecie').waitFor();
    check(mcp('MCP trzecie').join() === 'mcp__alfa__alfa_tool', `new chat: ${mcp('MCP trzecie')}`);
    await menu();
    await page.getByRole('switch', { name: 'beta' }).click(); // beta on again in this chat
    await until('the switch', async () => (await state('beta')) === 'true');
    await closeMenu();

    // Ustawienia → MCP: alfa off for every chat; the chat's menu no longer lists it.
    await page.keyboard.press('Control+,');
    await dialog.getByRole('tab', { name: 'MCP' }).click();
    await dialog.getByRole('tab', { name: /alfa/ }).click();
    const enabled = dialog.getByRole('switch', { name: 'Włączony' });
    check((await enabled.getAttribute('aria-checked')) === 'true', 'alfa is not shown as on');
    await enabled.click();
    await until('the switch', async () => (await enabled.getAttribute('aria-checked')) === 'false');
    await dialog.getByRole('tab', { name: /alfa/ }).getByText('wył.').waitFor();
    check((await invoke('list_mcp_servers')).find((x) => x.name === 'alfa').disabled === true, 'not saved');
    check((await dialog.locator('.summary').first().innerText()).includes('1 z 1'), 'the count ignores it');
    await closeSettings();
    await ask('Pytanie MCP czwarte');
    await (await answer()).getByText('Odpowiedź: Pytanie MCP czwarte').waitFor();
    check(mcp('MCP czwarte').join() === 'mcp__beta__beta_tool', `alfa still offered: ${mcp('MCP czwarte')}`);
    await menu();
    check((await page.getByRole('switch', { name: 'alfa' }).count()) === 0, 'the menu lists a server that is off');
    await closeMenu();
    // And back on.
    await page.keyboard.press('Control+,');
    await dialog.getByRole('tab', { name: 'MCP' }).click();
    await dialog.getByRole('tab', { name: /alfa/ }).click();
    await dialog.getByRole('switch', { name: 'Włączony' }).click();
    await until('saved', async () => (await invoke('list_mcp_servers')).every((x) => !x.disabled));
    await closeSettings();
  },

  'a long document goes as matching fragments': async () => {
    await newChat();
    const filler = (n) =>
      `Rozdział ${n}. ${'Zwykłe zdanie o niczym szczególnym w tej sprawie. '.repeat(20)}\n\n`;
    const pages = Array.from({ length: 200 }, (_, n) => filler(n));
    pages[137] = 'Okres wypowiedzenia umowy najmu lokalu wynosi siedemnaście tygodni.\n\n';
    const file = { name: 'umowa.txt', mimeType: 'text/plain', buffer: Buffer.from(pages.join('')) };
    await page.locator('input[type=file]').setInputFiles(file);
    await page
      .getByText(/za długi w całości/)
      .first()
      .waitFor();
    await ask('Jaki jest okres wypowiedzenia najmu?');
    await answer();
    const sent = await until('the question', () => asked('okres wypowiedzenia')[0]);
    check(sent.all.includes('siedemnaście tygodni'), 'the right fragment is missing');
    check(sent.all.length < 80_000, `too much was sent: ${sent.all.length}`);
    await page.getByText(/Fragmenty z: umowa\.txt/).waitFor();
  },

  'dictation puts the words in the field': async () => {
    await invoke('set_config', { patch: { speechUrl: mock.url } });
    await page.reload();
    await page.locator('.chat-composer textarea').waitFor();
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

  'a question bigger than the context says what it costs instead of passing quietly': async () => {
    const before = await invoke('get_config');
    try {
      await invoke('set_config', { patch: { contextLength: 4000, maxTokens: 1000 } });
      await newChat();
      await ask(`Długie pytanie ${'słowo '.repeat(3000)}`);
      await page.getByText(/nie mieści się w kontekście modelu \(4000 tokenów\)/).waitFor();
      await page.getByText(/miejsce na odpowiedź 1000/).waitFor();
    } finally {
      await invoke('set_config', { patch: { contextLength: before.contextLength, maxTokens: before.maxTokens } });
    }
  },

  'a long chat is summarized in parts that each fit a small window': async () => {
    const before = await invoke('get_config');
    const summaries = () => mock.requests.filter((r) => r.ask?.messages && /Rozmowa do streszczenia/.test(JSON.stringify(r.ask.messages)));
    try {
      await invoke('set_config', { patch: { contextLength: 262144, maxTokens: 1000, autoCompact: false } });
      await newChat();
      for (let i = 1; i <= 8; i++) {
        await ask(`Część ${i}: ${'długi tekst '.repeat(500)}`);
        await (await answer()).getByText(`Odpowiedź: Część ${i}`).waitFor();
      }
      const session = (await invoke('list_sessions')).sort((x, y) => y.updatedAt - x.updatedAt)[0];
      const asked = summaries().length;
      await invoke('set_config', { patch: { contextLength: 8192 } });
      const summary = await invoke('compact_session', { sessionId: session.id, model: session.model });
      check(summary && summary.upto > 0, 'nothing summarized');
      const sent = summaries().slice(asked);
      check(sent.length > 1, `one request for all of it: ${sent.length}`);
      for (const r of sent) {
        const chars = JSON.stringify(r.ask.messages).length;
        check(chars / 3 + r.ask.max_tokens <= 8192, `a part does not fit: ${chars} chars + ${r.ask.max_tokens}`);
      }
    } finally {
      await invoke('set_config', {
        patch: { contextLength: before.contextLength, maxTokens: before.maxTokens, autoCompact: before.autoCompact },
      });
    }
  },

  'the model check shows each parameter and keeps only what the user accepts': async () => {
    const model = (await invoke('get_config')).model;
    try {
      mock.refuseTools = true;
      await page.keyboard.press('Control+,');
      const dialog = page.getByRole('dialog', { name: 'Ustawienia' });
      await dialog.getByRole('tab', { name: 'Połączenie' }).click();
      await dialog.getByRole('button', { name: 'Sprawdź model' }).click();
      const tools = dialog.getByRole('row', { name: /Narzędzia/ });
      await tools.getByRole('cell', { name: 'nie działa' }).waitFor();
      await dialog.getByRole('row', { name: /Zwykła odpowiedź/ }).waitFor();
      check(!(await invoke('get_config')).modelChecks.length, 'a verdict was kept before it was accepted');
      await dialog.getByRole('button', { name: 'Przyjmij wynik: Narzędzia' }).click();
      await until('the kept verdict', async () =>
        (await invoke('get_config')).modelChecks.find((c) => c.part === 'tools' && !c.works && c.model === model),
      );
      await dialog.getByRole('button', { name: 'Zapomnij ustalenia o tym modelu' }).click();
      await until('nothing kept', async () => !(await invoke('get_config')).modelChecks.length);
      await page.keyboard.press('Escape');
    } finally {
      mock.refuseTools = false;
      await invoke('forget_model_checks', { model });
    }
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
    // The chat on screen before may still show its own answer for a moment.
    await until('the answer in the chat', async () => (await (await answer()).innerText()).includes('Wypisz nowości'));
  },

  'a Qwen model thinks and calls tools the way Qwen does': async () => {
    await invoke('set_config', { patch: { model: 'Qwen3.6-27B' } });
    try {
      await page.reload();
      await newChat();
      await ask('#qwen Która godzina?');
      const reply = await (await answer()).innerText();
      check(reply.includes('Jest po południu.'), `answer: ${reply}`);
      check(!reply.includes('think>') && !reply.includes('tool_call'), `tags shown: ${reply}`);
      const [first, second] = asked('#qwen');
      check(first.ask.top_k === 20, `top_k: ${first.ask.top_k}`);
      check(second?.step === 1, 'the call written in the thinking did not run');
      const step = second.ask.messages.at(-2);
      check(
        step.role === 'assistant' && step.reasoning_content?.includes('Muszę sprawdzić'),
        `thinking not sent back: ${JSON.stringify(step)}`,
      );
      // Other models: as before.
      const other = asked('').find((r) => r.ask.model === 'mock-a' && !r.title);
      check(
        other && !('top_k' in other.ask) && !other.all.includes('reasoning_content'),
        'mock-a changed',
      );
    } finally {
      await invoke('set_config', { patch: { model: 'mock-a' } });
      await page.reload();
      // The next steps use shortcuts: the window must have the keyboard again.
      await page.locator('.chat-composer textarea').focus();
    }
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

  'a second start shows the running window and ends': async () => {
    // The Start-menu icon while the window sits in the tray: no second copy on the same database.
    const began = Date.now();
    const second = spawnSync(path.join(appDir, 'lLLM.exe'), { cwd: appDir, timeout: 15_000 });
    check(
      second.status === 0,
      `the second copy did not end by itself (${second.status ?? second.error})`,
    );
    check(Date.now() - began < 10_000, `it took ${Date.now() - began} ms`);
    await invoke('list_sessions'); // the first copy still answers
  },

  'a second start while the first has not published its port steps back without starting': async () => {
    // The moment between taking the lock and writing lLLM.port (or a copy that hangs): the second
    // start must not run a second scheduler on the same database — it asks for a while and ends.
    const portFile = path.join(appDir, 'lLLM.port');
    const port = readFileSync(portFile, 'utf8');
    rmSync(portFile);
    try {
      const began = Date.now();
      const second = spawnSync(path.join(appDir, 'lLLM.exe'), { cwd: appDir, timeout: 20_000 });
      const took = Date.now() - began;
      check(second.status === 0, `the second copy did not end by itself (${second.status ?? second.error})`);
      check(took >= 3_000 && took < 15_000, `it gave up after ${took} ms`);
      check(!existsSync(portFile), 'the second copy started and wrote its own port');
    } finally {
      writeFileSync(portFile, port);
    }
    await invoke('list_sessions'); // the first copy still answers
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
  // Two stand-in MCP servers (scripts/e2e/fake-mcp.mjs), one tool each.
  const fake = path.join(ROOT, 'scripts', 'e2e', 'fake-mcp.mjs');
  const fakeServer = (id, name) => ({
    id,
    name,
    transport: 'stdio',
    command: 'node',
    args: [fake, `${name}_tool`],
    url: '',
    env: {},
    cwd: '',
    trusted: true,
  });
  const mcpServers = [fakeServer('m1', 'alfa'), fakeServer('m2', 'beta')];
  await prepare({ settings: { model: 'mock-a', mcpServers } });
  await start();
  for (const [name, step] of Object.entries(STEPS)) {
    if (only && !name.includes(only)) continue;
    problems.length = 0;
    const began = Date.now();
    try {
      const note = await step();
      check(problems.length === 0, problems.join('\n    '));
      console.log(
        `  ok    ${name}${note ? ` (${note})` : ''} · ${((Date.now() - began) / 1000).toFixed(1)} s`,
      );
    } catch (e) {
      failed++;
      const shot = path.join(SHOTS, `${name.replace(/[^a-z]+/gi, '-').slice(0, 50)}.png`);
      await page.screenshot({ path: shot }).catch(() => {});
      console.log(
        `  FAIL  ${name}\n    ${String(e.message).split('\n').slice(0, 8).join('\n    ')}\n    ${shot}`,
      );
      await page.keyboard.press('Escape').catch(() => {});
      await page.keyboard.press('Escape').catch(() => {});
    }
  }
} finally {
  await cleanUp();
}
console.log(failed ? `${failed} failed` : 'The app works.');
process.exit(failed ? 1 : 0);
