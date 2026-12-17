// Pictures of the app for the project page (docs/index.html) and README: `npm run app:build`, then
// `npm run site:shots` (Windows). Real windows of the built app with a made-up shop project and
// scripted answers, so they come out the same every time. `-- <name>` takes just the matching ones.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import path from 'node:path';
import {
  ROOT,
  answer,
  appDir,
  ask,
  button,
  cleanUp,
  home,
  invoke,
  page,
  prepare,
  sleep,
  start,
  until,
} from './app.mjs';

const OUT = path.join(ROOT, 'docs', 'screenshots');
const only = process.argv[2];
// Its path shows in the pictures, so it must not hold the name of the person who takes them.
const demo = 'C:\\Users\\Public\\lLLM-demo';
const project = path.join(demo, 'sklep');
if (existsSync(demo)) {
  console.error(`${demo} already exists: remove it first.`);
  process.exit(1);
}

const FILES = {
  'sql/orders.sql':
    'SELECT o.id, o.total, c.name\nFROM orders o\nJOIN customers c ON c.id = o.customer_id\nWHERE o.customer_id = $1\nORDER BY o.created_at DESC;\n',
  'migrations/003_orders.sql':
    'CREATE TABLE orders (id bigint PRIMARY KEY, customer_id bigint, total numeric, created_at timestamptz);\n\nCREATE INDEX orders_created_idx ON orders (created_at);\n',
  'src/koszyk.js':
    "const { rabat } = require('./rabat');\n\nfunction suma(pozycje) {\n  let razem = 0;\n  for (const p of pozycje) razem += p.cena;\n  return rabat(razem);\n}\n\nmodule.exports = { suma };\n",
  'src/rabat.js':
    '// 10% od 200 zł\nexports.rabat = (kwota) => (kwota > 200 ? kwota * 0.9 : kwota);\n',
  'test/koszyk.test.js':
    "const { suma } = require('../src/koszyk');\nconst razem = suma([{ cena: 50, ile: 3 }]);\nif (razem !== 150) throw new Error(`3 × 50 zł to 150, a jest ${razem}`);\nconsole.log('✔ koszyk: 3 testy');\n",
  'package.json': '{\n  "name": "sklep",\n  "scripts": { "test": "node test/koszyk.test.js" }\n}\n',
};

const PAGE = `<!DOCTYPE html>
<html lang="pl"><style>
body{margin:0;min-height:100vh;display:grid;place-items:center;font:16px system-ui;background:linear-gradient(140deg,#eef3ff,#f9f1ff);color:#1c2230}
.karta{width:250px;padding:26px;background:#fff;border-radius:18px;box-shadow:0 18px 50px #3f67e033}
h1{margin:0;font-size:20px}.cena{margin:10px 0;font-size:38px;font-weight:700;color:#3f67e0}
li{margin:7px 0}button{width:100%;padding:12px;border:0;border-radius:10px;background:#3f67e0;color:#fff;font:600 15px system-ui}
</style><div class="karta"><h1>Plan Pro</h1><div class="cena">49 zł</div>
<ul><li>bez limitu zamówień</li><li>raporty PDF</li><li>wsparcie 24 h</li></ul>
<button onclick="this.textContent='Dodano ✓'">Wybieram</button></div></html>`;

/** What the stand-in model answers: the first entry whose words are in the question. */
const TALKS = [
  {
    words: 'zamówienia klienta',
    title: 'Wolne zapytanie o zamówienia',
    run: (step) =>
      [
        {
          think: 'Najpierw zobaczę zapytanie, potem sprawdzę, jakie indeksy ma tabela.',
          call: ['read_file', { path: 'sql/orders.sql' }],
        },
        { call: ['search_files', { path: 'migrations', pattern: 'CREATE INDEX' }] },
      ][step] ?? {
        say: 'Przyczyna: na `orders.customer_id` nie ma indeksu, więc baza przegląda całą tabelę, a potem sortuje wynik.\n\nDodaj indeks złożony — obsłuży i filtr, i sortowanie:\n\n```sql\nCREATE INDEX CONCURRENTLY orders_customer_created_idx\n    ON orders (customer_id, created_at DESC);\n```\n\nMogę dopisać to jako migrację **004_orders_customer_idx.sql**.',
      },
  },
  {
    words: 'koszyk liczy',
    title: 'Błąd w sumie koszyka',
    run: (step) =>
      [
        { call: ['read_file', { path: 'src/koszyk.js' }] },
        {
          call: [
            'edit_file',
            {
              path: 'src/koszyk.js',
              old_text: 'razem += p.cena;',
              new_text: 'razem += p.cena * p.ile;',
            },
          ],
        },
      ][step] ?? {
        say: 'Suma pomijała liczbę sztuk. Teraz cena jest mnożona przez `ile`, a test koszyka przechodzi.',
      },
  },
  {
    words: 'Przejrzyj obsługę rabatów',
    title: 'Przegląd rabatów',
    run: (step) =>
      [{ call: ['read_file', { path: 'src/rabat.js' }] }][step] ?? {
        say: 'W `src/rabat.js` próg jest **wyłączny**: przy dokładnie 200 zł rabat się nie nalicza, choć komentarz mówi „od 200 zł”.\n\n- linia 2: `kwota > 200` → powinno być `>=`\n- brak testu dla kwoty granicznej',
      },
  },
  {
    words: 'przed wydaniem',
    title: 'Przegląd przed wydaniem',
    run: (step) =>
      [
        {
          call: [
            'delegate_task',
            {
              title: 'Przegląd rabatów',
              task: 'Przejrzyj obsługę rabatów w src/rabat.js i wypisz błędy z numerami linii.',
            },
          ],
        },
      ][step] ?? {
        say: 'Przed wydaniem popraw jedną rzecz: rabat nie nalicza się przy dokładnie 200 zł (`src/rabat.js`, linia 2). Reszta wygląda dobrze.',
      },
  },
  {
    words: 'kartę z cennikiem',
    title: 'Karta cennika',
    run: () => ({
      say: `Gotowa karta, przycisk reaguje na kliknięcie:\n\n\`\`\`html\n${PAGE}\n\`\`\``,
    }),
  },
  {
    words: 'rata kredytu',
    title: 'Rata kredytu',
    run: () => ({
      say: 'Stałą ratę liczy wzór na kredyt annuitetowy:\n\n$$R = K \\cdot \\frac{q^n (q - 1)}{q^n - 1}, \\qquad q = 1 + \\frac{r}{12}$$\n\ngdzie $K$ to kwota, $r$ — oprocentowanie roczne, a $n$ — liczba rat.\n\n```python\ndef rata(kwota: float, roczne: float, raty: int) -> float:\n    q = 1 + roczne / 12  # oprocentowanie miesięczne\n    return kwota * q**raty * (q - 1) / (q**raty - 1)\n```\n\n| kwota | raty | rata |\n|---|--:|--:|\n| 100 000 zł | 120 | 1161 zł |\n| 100 000 zł | 240 | 775 zł |',
    }),
  },
  {
    words: 'wypowiedzenia',
    title: 'Umowa najmu biura',
    run: () => ({
      say: 'Okres wypowiedzenia to **trzy miesiące**, liczone od końca miesiąca, w którym złożono pismo (§ 7 umowy).\n\nWypowiedzenie musi być na piśmie. Kaucja wraca w ciągu 30 dni od oddania lokalu.',
    }),
  },
  {
    words: 'hasłem przewodnim',
    title: 'Hasło dla sklepu',
    run: (_step, _last, model) => ({
      say:
        model === 'lokalny-35b'
          ? '**„Dobre rzeczy, prosto do domu.”**\n\nKrótkie, zrozumiałe i mówi o dostawie. Sprawdzi się na stronie i na paczce.'
          : 'Oto trzy propozycje:\n\n1. „Zakupy bez wychodzenia”\n2. „Wszystko w jednym koszyku”\n3. „Klik i jest”',
    }),
  },
];
const talk = (question) => TALKS.find((t) => question.includes(t.words));

let cdp;
/** Half as many pixels again as the window shows, so that the pictures stay sharp. */
const size = (height, sharper = 1.5) =>
  cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 1200,
    height,
    deviceScaleFactor: sharper,
    mobile: false,
  });
const settle = (ms = 500) => sleep(ms);
async function open(title) {
  await page.locator('app-sessions .title', { hasText: title }).first().click();
  await settle(700);
}
async function chat(question, { folder, setup } = {}) {
  await page.keyboard.press('Control+n');
  await until('an empty chat', async () => (await page.locator('.msg').count()) === 0);
  if (folder || setup) {
    // The folder dialog is the system's own window: the folder is set through the bridge instead.
    const session = await invoke('create_session', { title: 'Nowa' });
    if (folder) await invoke('set_session_folders', { sessionId: session.id, dirs: [folder] });
    await setup?.(session.id);
    await reload();
    await open('Nowa');
  }
  await ask(question);
  await sleep(300);
  while (!(await button('Wyślij').count())) {
    const allow = button(/^Zezwól$/);
    if (await allow.count()) await allow.click().catch(() => {});
    await sleep(150);
  }
  await answer();
  await settle(900); // the model names the chat a moment later
}
async function reload() {
  await page.reload();
  await page.locator('.chat-composer textarea').waitFor();
  await settle();
}
/** Older chats, so that the list does not look empty. */
function history() {
  const db = new DatabaseSync(path.join(appDir, 'lLLM.db'));
  const day = 86_400_000;
  const rows = [
    ['Plan migracji na PostgreSQL 18', 1, true],
    ['Tłumaczenie regulaminu sklepu', 1.2, false],
    ['Skrypt kopii zapasowej NAS', 3, false],
    ['Pomysły na nazwę projektu', 4.1, false],
  ];
  for (const [title, ago, pinned] of rows) {
    const at = Math.round(Date.now() - ago * day);
    db.prepare(
      'INSERT INTO sessions (id, title, created_at, updated_at, model, pinned_at) VALUES (?, ?, ?, ?, ?, ?)',
    ).run(`demo-${at}`, title, at, at, 'lokalny-12b', pinned ? at : null);
  }
  db.close();
}
async function shot(name) {
  await page.mouse.move(700, 5);
  await settle();
  // Without the focus ring around the message field; menus and dialogs keep theirs (and Esc).
  await page
    .locator('.chat-composer textarea')
    .first()
    .evaluate((el) => el.blur());
  const { data } = await cdp.send('Page.captureScreenshot', { format: 'png' });
  writeFileSync(path.join(OUT, `${name}.png`), Buffer.from(data, 'base64'));
  console.log(`  ${name}.png`);
}

const SHOTS = {
  'chat-agent': async () => {
    await chat(
      'Zapytanie o zamówienia klienta trwa ok. 8 sekund. Znajdź przyczynę i zaproponuj poprawkę.',
      {
        folder: project,
      },
    );
    await size(985);
    await shot('chat-agent');
    await size(750);
  },
  changes: async () => {
    await invoke('set_project_check', { dir: project, command: 'npm test', enabled: true });
    await chat('Przy kilku sztukach koszyk liczy za mało. Popraw to.', { folder: project });
    await button('Pokaż zmiany').click();
    await settle();
    await page.locator('.chat-feed').evaluate((el) => (el.scrollTop = el.scrollHeight));
    await shot('changes');
  },
  subtasks: async () => {
    await chat('Sprawdź projekt przed wydaniem, rabaty zleć osobno.', { folder: project });
    await button(/^Otwórz (obok|rozmowę)/, page.locator('app-subtask-card')).click();
    await settle(900);
    await shot('subtasks');
    await button(/^Zamknij panel/).click();
  },
  formulas: async () => {
    await chat('Jak policzyć, ile wyniesie rata kredytu? Pokaż wzór i funkcję w Pythonie.');
    await shot('formulas');
  },
  artifact: async () => {
    await chat('Zrób kartę z cennikiem planu Pro, 49 zł miesięcznie.');
    await size(750, 1); // the preview's frame is drawn apart and does not follow the scale
    await button('Podgląd').click();
    await settle(1200);
    await shot('artifact');
    await size(750);
    await page.keyboard.press('Escape');
  },
  knowledge: async () => {
    const docs = path.join(demo, 'Umowy');
    mkdirSync(docs);
    writeFileSync(
      path.join(docs, 'najem-biura.txt'),
      'Umowa najmu biura.\n\n§ 7. Okres wypowiedzenia umowy najmu wynosi trzy miesiące, od końca miesiąca.\n\n§ 8. Wypowiedzenie składa się na piśmie. Kaucja wraca w ciągu 30 dni.\n',
    );
    writeFileSync(
      path.join(docs, 'telefony.txt'),
      'Umowa na telefony. Okres wypowiedzenia: 30 dni.\n',
    );
    const base = await invoke('save_knowledge_base', { id: '', name: 'Umowy firmowe' });
    const db = new DatabaseSync(path.join(appDir, 'lLLM.db'));
    db.prepare('INSERT INTO knowledge_sources (base_id, path) VALUES (?, ?)').run(base, docs);
    db.close();
    await invoke('refresh_knowledge', { id: base });
    await until('the files', async () => (await invoke('knowledge_bases'))[0].docs === 2);
    await chat('Jaki jest okres wypowiedzenia najmu biura?', {
      setup: (sessionId) => invoke('set_session_knowledge', { sessionId, bases: [base] }),
    });
    await page.locator('.mode-chip').click();
    await button(/^Wiedza/).click();
    await shot('knowledge');
    await page.keyboard.press('Escape');
  },
  compare: async () => {
    await chat('Zaproponuj hasło. Ma być hasłem przewodnim małego sklepu internetowego.');
    await button('Porównaj').click();
    await page.getByRole('menuitem', { name: /lokalny-12b/ }).click();
    await sleep(500);
    await answer();
    await settle();
    await button('Porównaj').click();
    await page.getByRole('menuitem', { name: /obok siebie/ }).click();
    await shot('compare');
    await page.keyboard.press('Escape');
  },
  tasks: async () => {
    const task = (name, prompt, more) =>
      invoke('save_scheduled_task', {
        task: {
          id: '',
          name,
          prompt,
          days: [1, 2, 3, 4, 5],
          time: '08:00',
          everyHours: 0,
          folder: project,
          readOnly: true,
          enabled: true,
          lastRunMs: null,
          lastSession: null,
          lastError: null,
          nextRunMs: null,
          running: false,
          ...more,
        },
      });
    await task('Przegląd zależności', 'Sprawdź wersje pakietów.', { days: [5], time: '15:00' });
    await task(
      'Poranny przegląd projektu',
      'Przejrzyj commity z ostatniej doby i wypisz, na co warto zwrócić uwagę.',
    );
    await page.keyboard.press('Control+,');
    await page.getByRole('tab', { name: 'Zadania' }).click();
    await settle();
    await page.getByRole('button', { name: /Poranny przegląd/ }).click();
    await shot('tasks');
    await page.keyboard.press('Escape');
  },
  split: async () => {
    await open('Wolne zapytanie');
    for (const title of ['Błąd w sumie koszyka', 'Rata kredytu']) {
      const row = page.locator('app-sessions .item', { hasText: title }).first();
      await row.hover();
      await row.locator('.beside').click();
      await settle(700);
    }
    await shot('split');
  },
};

try {
  mkdirSync(project, { recursive: true });
  for (const [name, text] of Object.entries(FILES)) {
    mkdirSync(path.dirname(path.join(project, name)), { recursive: true });
    writeFileSync(path.join(project, name), text);
  }
  for (const args of [
    ['init', '-q', '-b', 'main'],
    ['config', 'user.email', 'demo@example.com'],
    ['config', 'user.name', 'Demo'],
    ['add', '-A'],
    ['commit', '-qm', 'start'],
  ])
    spawnSync('git', ['-C', project, ...args]);
  const server = {
    models: ['lokalny-35b', 'lokalny-12b'].map((id) => ({ id, max_model_len: 131072 })),
    title: (question) => talk(question)?.title ?? 'Rozmowa',
    // A believable pace: the reply's speed is in the pictures.
    pick: (question) => (step, last, model) => {
      const said = talk(question).run(step, last, model);
      const tokens = Math.round((said.say ?? '').length / 3.2);
      return {
        wait: 420,
        every: 90,
        usage: { prompt_tokens: 2400, completion_tokens: tokens },
        ...said,
      };
    },
  };
  await prepare({ server, settings: { model: 'lokalny-35b', recentModels: ['lokalny-12b'] } });
  await start();
  cdp = await page.context().newCDPSession(page);
  await size(750);
  history();
  await reload();
  mkdirSync(OUT, { recursive: true });
  for (const [name, take] of Object.entries(SHOTS)) {
    if (!only || name.includes(only)) await take();
  }
} catch (e) {
  console.error(e.message);
  await page?.screenshot({ path: path.join(home, '..', 'lllm-shot-failed.png') }).catch(() => {});
  process.exitCode = 1;
} finally {
  await cleanUp();
  rmSync(demo, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
process.exit();
