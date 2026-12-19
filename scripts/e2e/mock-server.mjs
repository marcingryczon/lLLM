// A stand-in for the model server: OpenAI's API with answers chosen by a `#word` in the question.
// Runs inside the smoke test, which reads what the app sent from `requests`.
import { createServer } from 'node:http';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const chunk = (delta, finish = null, more = {}) =>
  `data: ${JSON.stringify({ choices: [{ index: 0, delta, finish_reason: finish }], ...more })}\n\n`;
const textOf = (m) =>
  typeof m?.content === 'string'
    ? m.content
    : (m?.content ?? []).map((p) => p.text ?? '').join(' ');

const FORMATTED = [
  '## Wynik',
  '```js\nconst suma = (a, b) => a + b; // dodaje\n```',
  'Wzór: $E = mc^2$ oraz',
  '$$\\int_0^1 x^2 dx = \\frac{1}{3}$$',
  '| nazwa | ile |\n|---|--:|\n| jabłka | 12 |',
].join('\n\n');
const HOSTILE =
  '<img src=x onerror="window.__xss=1"><script>window.__xss=2</script>' +
  '<a href="javascript:window.__xss=3">klik</a><iframe src="https://example.com"></iframe>' +
  '<details open ontoggle="window.__xss=4">x</details> Koniec.';
const PAGE = '```html\n<h1>Podgląd</h1><script>document.body.dataset.ran = "tak"</script>\n```';

/** Answers by `#word`: text, or tool calls for the given step of the agent. */
const SCRIPTS = {
  format: () => ({ think: 'Zastanawiam się nad formatem.', say: FORMATTED }),
  xss: () => ({ say: HOSTILE }),
  page: () => ({ say: PAGE }),
  slow: () => ({ say: 'słowo '.repeat(600), every: 40 }),
  // Writes a file, then the model never answers: the smoke test closes the app meanwhile.
  crash: (step) =>
    step === 0
      ? { call: ['write_file', { path: 'zapisane.txt', content: 'z agenta' }] }
      : { say: 'Za późno.', wait: 60_000 },
  // The first edit is wrong on purpose: the project's check must send the agent back.
  fix: (step, last) => {
    const edit = (old_text, new_text) => ({
      call: ['edit_file', { path: 'kalkulator.js', old_text, new_text }],
    });
    if (step === 0) return edit('return a - b', 'return a * b');
    if (last.includes('BLAD')) return edit('return a * b', 'return a + b');
    return { say: 'Poprawione.' };
  },
  // Qwen3.6 on a server without a reasoning parser: the template opens <think> itself, so the
  // answer starts with the thinking and only closes it — and the call is written inside it.
  qwen: (step) =>
    step === 0
      ? {
          say:
            'Muszę sprawdzić godzinę.\n<tool_call>\n<function=get_local_time>\n</function>\n' +
            '</tool_call>\n</think>\n\n',
        }
      : { say: 'Jest po południu.' },
};

const MODELS = [
  { id: 'mock-a', max_model_len: 12000 },
  { id: 'mock-b', max_model_len: 200000 },
  { id: 'Qwen3.6-27B', max_model_len: 262144 },
];

/** `pick(question)` returns a script from the list above; `title(question)` names the chat. */
export async function startMock({
  models = MODELS,
  pick = (question) => SCRIPTS[question.match(/#(\w+)/)?.[1]],
  title: titleFor = () => 'Rozmowa próbna',
} = {}) {
  const requests = [];
  // `mock.down = true`: every chat request fails as an overloaded server would.
  // `mock.holdModels`: a promise the model list waits for (`modelsWaiting` counts who waits).
  // refuseStreamOptions: a server that rejects `stream_options` (400); plainJson: one that ignores
  // `stream: true` and answers with a single JSON document.
  const mock = { down: false, holdModels: null, modelsWaiting: 0, refuseStreamOptions: false, plainJson: false, refuseTools: false };
  const server = createServer(async (req, res) => {
    const body = [];
    for await (const c of req) body.push(c);
    const raw = Buffer.concat(body);
    const json = (status, value) => {
      res.writeHead(status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(value));
    };
    if (req.url.endsWith('/models')) {
      if (mock.holdModels) {
        mock.modelsWaiting++;
        await mock.holdModels;
        mock.modelsWaiting--;
      }
      return json(200, { data: models });
    }
    if (req.url.endsWith('/audio/transcriptions')) {
      requests.push({ url: req.url, size: raw.length, wav: raw.includes('WAVEfmt ') });
      return json(200, { text: 'tekst z mikrofonu' });
    }
    if (!req.url.endsWith('/chat/completions')) return json(404, { detail: 'Not Found' });

    const ask = JSON.parse(raw.toString('utf8'));
    const at = ask.messages.map((m) => m.role).lastIndexOf('user');
    const question = textOf(ask.messages[at]);
    const step = ask.messages.slice(at + 1).filter((m) => m.role === 'assistant').length;
    const title =
      !ask.tools && !!ask.max_tokens && ask.messages.length <= 3 && /tytuł|title/i.test(raw);
    requests.push({ url: req.url, ask, question, step, title, all: raw.toString('utf8') });
    // Questions in a row reach the model as one message: the newest is its last paragraph that is
    // not an attached file or a fragment.
    const newest =
      question
        .split('\n\n')
        .filter((p) => !p.startsWith('<'))
        .at(-1) ?? question;
    if (newest.includes('#error')) return json(500, { error: { message: 'model się przewrócił' } });
    if (mock.down) return json(503, { error: { message: 'serwer przeciążony' } });

    if (mock.refuseTools && ask.tools) {
      return json(400, { error: { message: 'tools are not supported for this model' } });
    }
    if (mock.refuseStreamOptions && ask.stream_options) {
      return json(400, { error: { message: 'Unrecognized request argument: stream_options' } });
    }

    const script = title ? null : pick(newest);
    const last = textOf(ask.messages.at(-1));
    const answer = title
      ? { say: titleFor(question) }
      : (script?.(step, last, ask.model) ?? { say: `Odpowiedź: ${question.slice(0, 80)}` });
    if (mock.plainJson) {
      const fn = answer.call && { name: answer.call[0], arguments: JSON.stringify(answer.call[1]) };
      const message = fn
        ? { role: 'assistant', content: null, tool_calls: [{ id: `c${requests.length}`, type: 'function', function: fn }] }
        : { role: 'assistant', content: answer.say, reasoning_content: answer.think ?? null };
      return json(200, {
        choices: [{ index: 0, message, finish_reason: fn ? 'tool_calls' : 'stop' }],
        usage: answer.usage ?? { prompt_tokens: 100, completion_tokens: 20 },
      });
    }
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    await sleep(answer.wait ?? 0);
    if (res.destroyed) return;
    for (const part of answer.think?.match(/[\s\S]{1,24}/g) ?? []) {
      res.write(chunk({ reasoning_content: part }));
      await sleep(answer.every ?? 2);
    }
    if (answer.call) {
      const [name, args] = answer.call;
      const fn = { name, arguments: JSON.stringify(args) };
      res.write(
        chunk({
          tool_calls: [{ index: 0, id: `c${requests.length}`, type: 'function', function: fn }],
        }),
      );
      res.write(chunk({}, 'tool_calls'));
    } else {
      for (const part of answer.say.match(/[\s\S]{1,24}/g) ?? []) {
        if (res.destroyed) return;
        res.write(chunk({ content: part }));
        await sleep(answer.every ?? 2);
      }
      res.write(
        chunk({}, 'stop', { usage: answer.usage ?? { prompt_tokens: 100, completion_tokens: 20 } }),
      );
    }
    res.end('data: [DONE]\n\n');
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  return Object.assign(mock, {
    url: `http://127.0.0.1:${server.address().port}`,
    requests,
    close: () => {
      server.closeAllConnections();
      server.close();
    },
  });
}
