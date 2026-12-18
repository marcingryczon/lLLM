# Próby odtworzeniowe do przeglądu lLLM 1.6.5

[Raport](ANALIZA-1.6.5.md) · [Plan dla Opusa](PLAN-OPUS-1.6.5.md)

To materiał roboczy do TDD. Próby są wyłączone ze zwykłego zestawu projektu. Wykonałem je w kopii źródeł i na tymczasowych kopiach aplikacji. Poniżej kod po sformatowaniu, z importami JS dostosowanymi do umieszczenia w `scripts/e2e`. Nie wymaga serwera LLM, kluczy ani prawdziwych rozmów.

## Dziewięć prób Rust

Aby odtworzyć wynik w roboczej kopii projektu, dołącz blok na końcu `src-tauri/src/lib.rs`, przejdź do `src-tauri` i wykonaj `cargo test --lib review_probes -- --nocapture`. W wersji 1.6.5 wszystkie dziewięć asercji kończy się niepowodzeniem. W docelowej implementacji przenieś wybrane sprawdzenia do modułów odpowiedzialnych za zachowanie i dostosuj je do nowego API.

| Próba | Obserwacja w 1.6.5 | Warunek docelowy |
|---|---|---|
| `stop_last` | Zarejestrowano tylko włączenie | Dokładnie jedno włączenie i wyłączenie po zakończeniu |
| `single_without_port` | Zwrócono prawo startu | Przy zajętej blokadzie także nowy stan „kopia nie odpowiada” jest poprawny, jeśli nie uruchamia zadań |
| `done_no_eof` | Oczekiwanie po terminatorze | Po poprawce sprawdzić dodatkowo `Completed` i treść `OK` |
| `switch_atomic` | Po błędzie aktywna historia kończy się na pytaniu | Ta sama aktywna odpowiedź i liczba wersji co przed próbą |
| `retry_without_replacement` | Brak poprzedniej odpowiedzi w obu interfejsach wersji | Jeśli stara odpowiedź pozostaje aktywna, testować tę odpowiedź zamiast wymagać selektora przy jednej wersji |
| `restore_vs_later_edits` | Po przywróceniu ginie C | Dodać rejestrację końcowego stanu B, potem oczekiwać konfliktu i zachowania C |
| `settings_failed_write` | Mimo błędu pamięć zawiera NEW | Po błędzie ustawienia w pamięci i na dysku pozostają spójne. Jeśli zmieni się sposób zapisu, wymusić awarię w warstwie zapisu |
| `same_document_names` | Jeden wpis źródła zamiast dwóch | Sprawdzić również różne identyfikatory źródeł w prompcie |
| `oversize` | Estymata po dopasowaniu nadal przewyższa limit | Jawny wynik przekroczenia jest lepszy od automatycznej utraty części pytania. Po zmianie sprawdzić sygnał nadmiaru i niezmienione pytanie |

```rust
#[cfg(test)]
mod review_probes {
    use super::*;
    #[test]
    fn stop_last() {
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let events2 = events.clone();
        let reg = cancel::Cancellations::with_power(Box::new(move |on| events2.lock().unwrap().push(on)));
        let t = reg.begin("a");
        assert!(reg.cancel("a"));
        reg.finish("a", &t);
        assert_eq!(*events.lock().unwrap(), [true, false]);
    }
    #[test]
    fn single_without_port() {
        let d = tempfile::tempdir().unwrap();
        let lock = std::fs::File::create(d.path().join("lLLM.lock")).unwrap();
        lock.lock().unwrap();
        assert!(matches!(single::claim(d.path(), || {}), single::Start::Running));
    }
    #[tokio::test]
    async fn done_no_eof() {
        use futures_util::StreamExt;
        let src = futures_util::stream::iter([Ok::<_, String>(
            "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"}}]}\n\ndata: [DONE]\n\n",
        )])
        .chain(futures_util::stream::pending());
        let result = tokio::time::timeout(
            std::time::Duration::from_millis(250),
            stream::consume_stream(src, &cancel::CancelToken::new(), |_| {}),
        )
        .await;
        assert!(result.is_ok(), "still waiting after [DONE]");
    }
    #[test]
    fn switch_atomic() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("test").unwrap().id;
        let q = db.add_message(&s, "user", "question", None, None, None, false).unwrap();
        db.add_message(&s, "assistant", "one", None, None, None, false).unwrap();
        db.keep_reply_as_version(&s, q.id).unwrap();
        db.truncate_after(&s, q.id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        db.add_message(&s, "assistant", "two", None, None, None, false).unwrap();
        db.conn()
            .execute_batch(
                "CREATE TRIGGER fail_write BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT,'write failed'); END;",
            )
            .unwrap();
        assert!(db.switch_reply_version(&s, 1).is_err());
        assert_eq!(db.messages_of(&s).unwrap().last().unwrap().content, "two");
    }
}
#[cfg(test)]
mod review_probes_more {
    use super::*;
    #[test]
    fn retry_without_replacement() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("test").unwrap().id;
        let q = db.add_message(&s, "user", "question", None, None, None, false).unwrap();
        db.add_message(&s, "assistant", "one", None, None, None, false).unwrap();
        db.keep_reply_as_version(&s, q.id).unwrap();
        db.truncate_after(&s, q.id).unwrap();
        assert!(
            db.reply_versions(&s).unwrap().is_some() || !db.reply_version_list(&s).unwrap().is_empty(),
            "no previous reply offered"
        );
    }
    #[test]
    fn restore_vs_later_edits() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("test").unwrap().id;
        let root = tempfile::tempdir().unwrap();
        let f = root.path().join("test.txt");
        std::fs::write(&f, "A").unwrap();
        db.backup_file(&s, "cp", &f).unwrap();
        std::fs::write(&f, "B").unwrap();
        std::fs::write(&f, "C").unwrap();
        let outcome = db.restore_checkpoint(&s, "cp");
        assert!(outcome.is_err() || std::fs::read_to_string(&f).unwrap() == "C", "later change overwritten");
    }
    #[test]
    fn settings_failed_write() {
        let root = tempfile::tempdir().unwrap();
        let f = root.path().join("config.json");
        let settings = config::ConfigStore::with_secret(f.clone(), Box::new(secret::MemorySecret::default()));
        let initial = settings.get().model;
        std::fs::create_dir(f.with_extension("json.tmp")).unwrap();
        assert!(settings.update(|v| v.model = "NEW".into()).is_err());
        assert_eq!(settings.get().model, initial);
    }
    #[test]
    fn same_document_names() {
        let db = Db::in_memory().unwrap();
        let s = db.create_session("test").unwrap().id;
        let root = tempfile::tempdir().unwrap();
        for name in ["Alpha", "Beta"] {
            let dir = root.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("README.md"), format!("Kod produktu: {name}")).unwrap();
        }
        let id = db.save_knowledge_base("", "test").unwrap();
        db.add_knowledge_sources(&id, &[root.path().display().to_string()]).unwrap();
        db.refresh_knowledge(&id, |_, _| {}).unwrap();
        db.set_session_knowledge(&s, &[id]).unwrap();
        let q = db.add_message(&s, "user", "Kod produktu", None, None, None, false).unwrap();
        db.add_context(&s, q.id, "Kod produktu", None).unwrap();
        let m = db.messages_of(&s).unwrap().pop().unwrap();
        println!("{:?} {:?}", m.context_files, m.context);
        assert_eq!(m.context_files.len(), 2);
    }
    #[test]
    fn oversize() {
        let msg = client::ChatMessage::user(&"x".repeat(30000));
        let budget = context::history_budget(8192, 2048);
        let (h, d) = context::fit_history(vec![msg], budget);
        let est = h.iter().map(context::estimate_tokens).sum::<usize>();
        println!("budget {budget} after {est} dropped {d}");
        assert!(est <= budget);
    }
}
```

## Cztery próby w prawdziwym oknie aplikacji

Po `npm run app:build` na Windows każdy blok zapisz jako osobny plik obok `scripts/e2e/app.mjs` i uruchom z katalogu projektu np. `node scripts/e2e/review-matrix.mjs`. Są to sondy diagnostyczne. Wypisują wyniki, więc sam kod wyjścia 0 nie dowodzi poprawności. W testach docelowych użyj `check`, `until` i kontrolowanych sygnałów serwera zamiast czekania określonej liczby milisekund. Przy zmianie sposobu wyboru katalogu danych upewnij się, że testowa instancja nadal używa własnego folderu tymczasowego.

### review-matrix.mjs

Dwa serwery i różne modele. Po opóźnieniu odpowiedzi A serwerem pozostaje B, lecz zapisana lista pochodzi od A. Dwie pierwsze konfiguracje odrzucają opcje, pozostałe rejestrują format żądania.

```js
import {
  prepare,
  start,
  cleanUp,
  page,
  mock,
  ask,
  answer,
  button,
  until,
  sleep,
  invoke,
} from "./app.mjs";
import { createServer } from "node:http";
const servers = [],
  rows = [];
let unblock,
  waiting = false;
async function endpoint(id) {
  const server = createServer(async (req, res) => {
    const a = [];
    for await (const x of req) a.push(x);
    const json = (status, data) => {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(JSON.stringify(data));
    };
    if (req.url.endsWith("/models")) {
      if (id === "A" && !waiting) {
        waiting = true;
        await new Promise((r) => (unblock = r));
      }
      return json(200, { data: [{ id, max_model_len: 16384 }] });
    }
    if (req.url.endsWith("/chat/completions")) {
      const b = JSON.parse(Buffer.concat(a).toString());
      rows.push({
        id,
        model: b.model,
        tools: b.tools?.map((x) => x.function.name),
        usage: b.stream_options,
        stream: b.stream,
        effort: b.reasoning_effort,
        template: b.chat_template_kwargs,
        top_k: b.top_k,
      });
      if (b.model === "only-text" && b.tools)
        return json(400, { error: { message: "tools unsupported" } });
      if (b.model === "minimal" && b.stream_options)
        return json(400, { error: { message: "stream_options unsupported" } });
      res.writeHead(200, { "content-type": "text/event-stream" });
      res.end(
        "data: " +
          JSON.stringify({
            choices: [{ delta: { content: "TEST OK" }, finish_reason: "stop" }],
          }) +
          "\n\ndata: [DONE]\n\n",
      );
      return;
    }
    json(404, {});
  });
  servers.push(server);
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return "http://127.0.0.1:" + server.address().port + "/v1";
}
try {
  await prepare({
    settings: {
      agentEnabled: false,
      webSearch: false,
      memoryEnabled: true,
      autoTitle: false,
      model: "mock-a",
    },
  });
  await start();
  await until("model", async () =>
    (await page.locator(".app-bar").innerText()).includes("mock-a"),
  );
  await ask("Czat z pamięcią");
  await answer();
  console.log(
    "regular chat tools with memory:",
    mock.requests[0].ask.tools?.map((x) => x.function.name),
  );
  const A = await endpoint("A"),
    B = await endpoint("B");
  await invoke("set_config", { patch: { apiBase: A, model: "A" } });
  const r = invoke("refresh_models");
  await until("delayed models request", () => waiting);
  await invoke("set_config", { patch: { apiBase: B, model: "B" } });
  console.log("new server list", await invoke("refresh_models"));
  unblock();
  await r;
  const cfg = await invoke("get_config");
  console.log(
    "after late response, active B:",
    cfg.apiBase === B,
    "saved models:",
    cfg.models,
  );
  for (const model of [
    "only-text",
    "minimal",
    "Qwen3.6-27B",
    "Qwen4-35B",
    "Qwen3-Coder",
    "Llama-3.3",
    "DeepSeek-R1",
    "Mistral",
    "gpt-oss-20b",
    "alias-coder",
  ]) {
    const s = await invoke("create_session", { title: model });
    await invoke("set_config", {
      patch: { model, reasoningEffort: "high", contextLength: 16384 },
    });
    await invoke(model === "only-text" ? "chat_agent" : "chat_stream", {
      req: { sessionId: s.id, model, message: "Napisz OK" },
    });
    const m = await invoke("get_messages", { sessionId: s.id });
    console.log(JSON.stringify(rows.at(-1)), m.at(-1)?.role);
  }
  console.log("total requests to B:", rows.length);
} finally {
  unblock?.();
  for (const s of servers) s.close();
  await cleanUp();
}
```

### review-plain.mjs

Zwykły czat. Wyłączony streaming nadal wyświetla fragmenty. Rozgałęzienie zaraz po odpowiedzi nie działa, po ponownym otwarciu rozmowy działa.

```js
import {
  prepare,
  start,
  cleanUp,
  page,
  mock,
  ask,
  answer,
  button,
  until,
  sleep,
  invoke,
} from "./app.mjs";
try {
  await prepare({
    settings: {
      agentEnabled: false,
      webSearch: false,
      memoryEnabled: false,
      stream: false,
      autoTitle: false,
      model: "mock-a",
    },
  });
  await start();
  await until("model", async () =>
    (await page.locator(".app-bar").innerText()).includes("mock-a"),
  );
  await ask("#slow zwykły czat");
  await sleep(900);
  console.log(
    "stream setting:",
    (await invoke("get_config")).stream,
    "sent:",
    mock.requests[0].ask.stream,
    "partial visible:",
    (await page.locator(".live-block").allInnerTexts())
      .join("")
      .includes("słowo"),
  );
  await answer();
  const lists = () => invoke("list_sessions");
  const [sid] = await lists();
  const msgs = await invoke("get_messages", { sessionId: sid.id });
  console.log(
    "persisted ids:",
    msgs.map((m) => m.id),
  );
  const fork = async () => {
    await page.locator(".msg-assistant").last().hover();
    await button(/Rozgałęź rozmowę/).click({ force: true });
    await sleep(700);
    console.log(
      "total sessions:",
      (await lists()).length,
      "error:",
      (await page.locator("body").innerText()).match(
        /message \d+ is not in session/,
      )?.[0] ?? "-",
    );
  };
  await fork();
  if ((await lists()).length === 1) {
    await page.reload();
    await page.locator(".chat-composer textarea").waitFor();
    await page.locator("app-sessions .title").first().click();
    await page.locator(".msg-assistant").last().waitFor();
    await fork();
  }
} finally {
  await cleanUp();
}
```

### review-compare.mjs

Porównanie. Nazwa widoczna przy odpowiedzi jest inna niż w bazie. Drugie ponowienie po zatrzymaniu serwera umożliwia sprawdzenie błędnego stanu indeksu wersji.

```js
import {
  prepare,
  start,
  cleanUp,
  page,
  mock,
  ask,
  answer,
  button,
  until,
  sleep,
  invoke,
} from "./app.mjs";
try {
  await prepare({
    settings: {
      agentEnabled: false,
      webSearch: false,
      memoryEnabled: false,
      autoTitle: false,
      model: "mock-a",
    },
    server: {
      pick: () => (step, last, model) => ({
        say: "Autor tej wersji to " + model,
      }),
    },
  });
  await start();
  await until("model", async () =>
    (await page.locator(".app-bar").innerText()).includes("mock-a"),
  );
  await ask("porównanie");
  await answer();
  await page.locator(".msg-assistant").last().hover();
  await button(/Porównaj z innym modelem/).click({ force: true });
  await page.locator(".compare-menu button", { hasText: "mock-b" }).click();
  await until("answer", async () =>
    (await page.locator(".msg-assistant").allInnerTexts())
      .join("")
      .includes("Autor tej wersji to mock-b"),
  );
  await sleep(450);
  const [session] = await invoke("list_sessions");
  const sessionId = session.id;
  const msgs = await invoke("get_messages", { sessionId });
  console.log(
    "requests",
    mock.requests.map((r) => r.ask.model),
    "stored model",
    msgs.at(-1).model,
    "shown:",
    (await page.locator(".msg-assistant").last().innerText()).slice(0, 170),
  );
  mock.close();
  await page.locator(".msg-assistant").last().hover();
  await button(/Ponów odpowiedź/).click({ force: true });
  await sleep(1400);
  console.log(
    "after failed retry, assistant messages:",
    await page.locator(".msg-assistant").count(),
    "version state:",
    await invoke("reply_versions", { sessionId }),
    "list:",
    (await invoke("reply_version_list", { sessionId })).length,
    "version buttons:",
    await page.getByRole("button", { name: "Poprzednia wersja" }).count(),
  );
} finally {
  await cleanUp();
}
```

### review-panes.mjs

Zamknięcie panelu i przerwanie podczas przygotowania pytania. Sprawdź treść kolejki oraz liczbę wywołań modelu po Stop.

```js
import {
  prepare,
  start,
  cleanUp,
  page,
  mock,
  ask,
  answer,
  button,
  until,
  sleep,
  invoke,
} from "./app.mjs";
import { createServer } from "node:http";
let server, unblock;
try {
  await prepare({
    settings: {
      agentEnabled: true,
      webSearch: false,
      memoryEnabled: false,
      autoTitle: false,
      model: "mock-a",
    },
  });
  await start();
  await until("model", async () =>
    (await page.locator(".app-bar").innerText()).includes("mock-a"),
  );
  await ask("Pierwszy");
  await answer();
  await page.keyboard.press("Control+n");
  await sleep(300);
  await ask("Drugi");
  await answer();
  const row = page
    .locator("app-sessions .title", { hasText: "Pierwszy" })
    .first();
  await row.click({ modifiers: ["Control"] });
  await page.locator(".pane-close").first().waitFor();
  const pane = page.locator(".pane").filter({ hasText: "Pierwszy" }).first();
  const box = pane.locator(".chat-composer textarea");
  await box.fill("#slow");
  await page.keyboard.press("Enter");
  await until("slow", async () =>
    (await pane.locator(".live-block").allInnerTexts())
      .join("")
      .includes("słowo"),
  );
  await box.fill("kolejka-test");
  await page.keyboard.press("Enter");
  await sleep(300);
  console.log(
    "before close, has queue:",
    (await pane.innerText()).includes("kolejka-test"),
  );
  await pane.locator(".pane-close").click();
  await sleep(400);
  await row.click();
  await sleep(350);
  console.log(
    "after reopen, stop:",
    await page.getByRole("button", { name: "Zatrzymaj", exact: true }).count(),
    "live:",
    await page.locator(".live-block").count(),
    "has queue:",
    (await page.locator(".pane").innerText()).includes("kolejka-test"),
  );
  await sleep(7000);
  const ss = (await invoke("list_sessions")).find((x) =>
    x.title.includes("Pierwszy"),
  );
  const m = await invoke("get_messages", { sessionId: ss.id });
  console.log(
    "stored last reply length",
    m.at(-1)?.content?.length,
    "sent queued?",
    mock.requests.some((x) => x.question?.includes("kolejka-test")),
    "draft:",
    await page.locator(".chat-composer textarea").inputValue(),
  );
  let paused = false,
    chat = 0;
  server = createServer(async (req, res) => {
    if (req.url.endsWith("/models")) {
      if (!paused) {
        paused = true;
        await new Promise((r) => (unblock = r));
      }
      res.writeHead(200, { "content-type": "application/json" });
      res.end('{"data":[{"id":"slow-meta","max_model_len":8192}]}');
      return;
    }
    chat++;
    res.writeHead(200, { "content-type": "text/event-stream" });
    res.end(
      "data: " +
        JSON.stringify({
          choices: [
            {
              delta: { content: "answer despite stop" },
              finish_reason: "stop",
            },
          ],
        }) +
        "\n\ndata: [DONE]\n\n",
    );
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  await invoke("set_config", {
    patch: {
      apiBase: "http://127.0.0.1:" + server.address().port + "/v1",
      contextLength: 0,
    },
  });
  const s = await invoke("create_session", { title: "delay" });
  const send = invoke("chat_stream", {
    req: { sessionId: s.id, model: "slow-meta", message: "test" },
  });
  await until("model metadata", () => paused);
  const result = await invoke("cancel_chat", { sessionId: s.id });
  unblock();
  await send;
  console.log(
    "early stop returned",
    result,
    "chat requests",
    chat,
    "saved:",
    (await invoke("get_messages", { sessionId: s.id })).map((x) => x.role),
  );
} finally {
  unblock?.();
  server?.close();
  await cleanUp();
}
```
