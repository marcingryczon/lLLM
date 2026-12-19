// Performance test of the built app: `npm run app:build`, then `npm run test:perf` (Windows).
//
// Unit tests run with a handful of messages; here a copy of lLLM.exe opens a database with long
// chats (made directly in SQLite) and the window is measured over CDP: how fast a long chat opens,
// whether typing and a streamed reply stay smooth, how much memory the window keeps, and whether a
// jump to an old message still lands on it. Each number has a limit; the measured values are printed.
import { spawnSync } from "node:child_process";
import { deflateSync } from "node:zlib";
import { DatabaseSync } from "node:sqlite";
import path from "node:path";
import {
  appDir,
  ask,
  check,
  cleanUp,
  mock,
  page,
  prepare,
  problems,
  sleep,
  start,
  stop,
  until,
  invoke,
} from "./app.mjs";

/** What the window may take at most (measured on a usual laptop; about twice the usual values). */
const LIMITS = {
  openMs: 2000,
  typedMs: 50,
  freezeMs: 250,
  busyPercent: 60,
  pageMb: 600,
  listRows: 150,
  prepareMs: 6000,
};
const SIDEBAR = 3000; // chats in the list, the newest drawn first
const LONG = 500; // turns = 1000 messages

const CODE =
  "```ts\nexport function total(items: Item[]): number {\n  let sum = 0;\n  for (const i of items) sum += i.price * i.count;\n  return sum;\n}\n```";
const ANSWER = (i) =>
  `## Krok ${i}\n\nTo jest **odpowiedź** numer ${i} z \`kodem\` i listą:\n\n- pierwszy punkt\n- drugi punkt\n\n${CODE}\n\n| a | b |\n|---|---|\n| ${i} | 2 |\n\n${"Zwykły akapit z tekstem, który ma kilka zdań. ".repeat(8)}`;

function fill() {
  const db = new DatabaseSync(path.join(appDir, "lLLM.db"));
  const now = Date.now();
  db.exec("BEGIN");
  const session = db.prepare(
    "INSERT INTO sessions (id,title,created_at,updated_at,model) VALUES (?,?,?,?,?)",
  );
  const message = db.prepare(
    "INSERT INTO messages (session_id,role,content,timestamp,model) VALUES (?,?,?,?,?)",
  );
  const talk = (id, title, at, turns, special = {}) => {
    session.run(id, title, at, at, "mock-a");
    for (let i = 0; i < turns; i++) {
      message.run(
        id,
        "user",
        special[i] ?? `Pytanie ${i} o sumę zamówienia?`,
        now,
        null,
      );
      message.run(id, "assistant", ANSWER(i), now, "mock-a");
    }
  };
  for (let i = 0; i < SIDEBAR; i++)
    talk(`old-${i}`, `Stara rozmowa ${i}`, now - 3_600_000 * (1 + i), 2);
  talk("long", "Długa rozmowa", now - 1, LONG, {
    120: "Pytanie o marchewkowy budżet projektu?",
  });
  db.exec("COMMIT");
  db.close();
}

/** A 4000×3000 photo-like PNG (a gradient with noise, so it does not shrink to nothing). */
function photo(width = 4000, height = 3000) {
  const row = width * 3 + 1;
  const raw = Buffer.alloc(row * height);
  let seed = 7;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      seed = (seed * 1103515245 + 12345) & 0x7fffffff;
      const noise = seed % 24;
      const at = y * row + 1 + x * 3;
      raw[at] = ((x * 255) / width + noise) & 255;
      raw[at + 1] = ((y * 255) / height + noise) & 255;
      raw[at + 2] = (((x + y) * 128) / width + noise) & 255;
    }
  }
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (buf) => {
    let c = 0xffffffff;
    for (const b of buf) c = crcTable[(c ^ b) & 255] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(data.length, 0);
    head.write(type, 4, "ascii");
    const tail = Buffer.alloc(4);
    tail.writeUInt32BE(crc(Buffer.concat([head.subarray(4), data])), 0);
    return Buffer.concat([head, data, tail]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 1 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/**
 * How long `inspect_attachment` takes for one file, from Node through the window to Rust. Nearly
 * all of it is carrying the base64 text (the same bytes refused at once by a broken header take as
 * long), so preparing the file again when the message goes costs little and is not cached.
 */
async function preparing(name, bytes) {
  const input = { name, mime: "", dataBase64: bytes.toString("base64") };
  const at = performance.now();
  await invoke("inspect_attachment", { input, model: "mock-a" });
  return performance.now() - at;
}

const metrics = async (cdp) =>
  Object.fromEntries(
    (await cdp.send("Performance.getMetrics")).metrics.map((m) => [
      m.name,
      m.value,
    ]),
  );

/** Private memory of the app's page processes (WebView2 renderers), MB, after a garbage collection. */
async function pageMemory(cdp) {
  await cdp.send("HeapProfiler.collectGarbage");
  await sleep(5000);
  const exe = path.join(appDir, "lLLM.exe").replace(/'/g, "''");
  const ps = `$all = Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,ExecutablePath,CommandLine
$ids = @($all | Where-Object { $_.ExecutablePath -eq '${exe}' } | ForEach-Object { $_.ProcessId }); $n = 0
while ($ids.Count -ne $n) { $n = $ids.Count; $ids = @($all | Where-Object { $ids -contains $_.ProcessId -or $ids -contains $_.ParentProcessId } | ForEach-Object { $_.ProcessId }) }
($all | Where-Object { $ids -contains $_.ProcessId -and $_.CommandLine -match '--type=renderer' } | ForEach-Object { (Get-Process -Id $_.ProcessId).PrivateMemorySize64 } | Measure-Object -Sum).Sum / 1MB`;
  const out = spawnSync("powershell", ["-NoProfile", "-Command", ps], {
    encoding: "utf8",
  });
  const mb = Number(out.stdout.trim().replace(",", "."));
  check(mb > 0, `no memory reading: ${out.stdout}${out.stderr}`);
  return mb;
}

const results = [];
function measured(name, value, limit, unit) {
  const ok = value <= limit;
  results.push(ok);
  console.log(
    `  ${ok ? "ok  " : "FAIL"}  ${name}: ${value.toFixed(0)} ${unit} (limit ${limit})`,
  );
}

try {
  await prepare({
    server: {
      pick: (q) =>
        q.includes("#stream")
          ? () => ({ say: ANSWER(1).repeat(8), every: 15 })
          : undefined,
    },
    settings: {
      model: "mock-a",
      memoryEnabled: false,
      agentEnabled: false,
      autoTitle: false,
    },
  });
  // The first start creates the database; the chats go in while the app is closed.
  await start();
  await stop();
  fill();
  await start();
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Performance.enable");
  await page
    .locator("app-sessions .title", { hasText: "Długa rozmowa" })
    .first()
    .waitFor();
  const rows = await page.locator("app-sessions li.item").count();
  measured(
    `rows drawn of ${SIDEBAR + 1} chats in the list`,
    rows,
    LIMITS.listRows,
    "rows",
  );

  const opened = await page.evaluate(async (count) => {
    const row = [...document.querySelectorAll("app-sessions .title")].find(
      (e) => e.textContent.includes("Długa rozmowa"),
    );
    const t = performance.now();
    row.click();
    while (document.querySelectorAll(".chat-feed .msg").length !== count) {
      if (performance.now() - t > 30_000) return 30_000;
      await new Promise(requestAnimationFrame);
    }
    await new Promise(requestAnimationFrame);
    return performance.now() - t;
  }, LONG * 2);
  measured(
    `a chat of ${LONG * 2} messages opens in`,
    opened,
    LIMITS.openMs,
    "ms",
  );

  const atEnd = await page.evaluate(async () => {
    for (let i = 0; i < 10; i++) await new Promise(requestAnimationFrame);
    const f = document.querySelector(".chat-feed");
    return f.scrollHeight - f.scrollTop - f.clientHeight;
  });
  check(atEnd <= 48, `the chat did not open at its end (${atEnd} px above it)`);

  const typed = await page.evaluate(async () => {
    const el = document.querySelector(".chat-composer textarea");
    el.focus();
    const times = [];
    for (let i = 0; i < 15; i++) {
      const s = performance.now();
      document.execCommand("insertText", false, "a");
      await new Promise(requestAnimationFrame);
      await new Promise((r) => setTimeout(r));
      times.push(performance.now() - s);
      await new Promise((r) => setTimeout(r, 60));
    }
    document.execCommand("selectAll");
    document.execCommand("delete");
    return times.sort((a, b) => a - b)[7];
  });
  measured("a typed letter is on screen after", typed, LIMITS.typedMs, "ms");

  // A streamed reply: watched from inside the page (a test tool polling the window would load it).
  await page.evaluate(() => {
    window.__freezes = [];
    new PerformanceObserver((l) =>
      l.getEntries().forEach((e) => window.__freezes.push(e.duration)),
    ).observe({
      type: "longtask",
    });
  });
  const before = await metrics(cdp);
  const began = Date.now();
  await ask("#stream");
  await sleep(500);
  await page.evaluate(
    () =>
      new Promise((done) => {
        const i = setInterval(
          () =>
            document.querySelector(".chat-stop") || (clearInterval(i), done()),
          200,
        );
      }),
  );
  const seconds = (Date.now() - began) / 1000;
  const after = await metrics(cdp);
  const freezes = await page.evaluate(() => window.__freezes);
  measured(
    "the longest freeze while a reply streams",
    Math.max(0, ...freezes),
    LIMITS.freezeMs,
    "ms",
  );
  measured(
    "the window is busy while a reply streams",
    ((after.TaskDuration - before.TaskDuration) / seconds) * 100,
    LIMITS.busyPercent,
    "%",
  );

  // A search hit far up: the message must be found although it is not drawn.
  await page.keyboard.press("Control+k");
  await page.locator(".palette-input").fill("marchewkowy");
  await page
    .getByRole("option", { name: /marchewkowy/ })
    .first()
    .waitFor();
  await page.keyboard.press("Enter");
  const place = await until("the message marked", () =>
    page.evaluate(async () => {
      const hit = document.querySelector(".msg.found");
      if (!hit) return null;
      for (let i = 0; i < 10; i++) await new Promise(requestAnimationFrame);
      const feed = document.querySelector(".chat-feed").getBoundingClientRect();
      const { top, bottom } = hit.getBoundingClientRect();
      return {
        top: top - feed.top,
        bottom: bottom - feed.top,
        height: feed.height,
      };
    }),
  );
  check(
    place.bottom > 0 && place.top < place.height,
    `the search hit is off the screen (${JSON.stringify(place)})`,
  );

  measured(
    "memory of the window with the long chat open",
    await pageMemory(cdp),
    LIMITS.pageMb,
    "MB",
  );

  // Attaching a file: the bytes cross to Rust and are prepared (a picture made lighter).
  const picture = photo();
  measured(
    `attaching a 12-megapixel photo (${(picture.length / 1048576).toFixed(1)} MB)`,
    await preparing("zdjecie.png", picture),
    LIMITS.prepareMs,
    "ms",
  );
  measured(
    "attaching a 10 MB text file",
    await preparing("dziennik.txt", Buffer.from("Wiersz dziennika z liczbami 12345.\n".repeat(300_000))),
    LIMITS.prepareMs,
    "ms",
  );
  check(problems.length === 0, problems.join("\n"));
} catch (e) {
  results.push(false);
  console.log(`  FAIL  ${e.message}`);
} finally {
  await cleanUp();
}
const failed = results.filter((ok) => !ok).length;
console.log(failed ? `${failed} failed` : "Fast enough.");
process.exit(failed ? 1 : 0);
