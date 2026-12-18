import { describe, expect, it, test } from 'vitest';
import { ChatModel } from './chat.model';

test('starts empty', () => {
  const m = new ChatModel();
  expect(m.messages()).toEqual([]);
  expect(m.live()).toBe('');
  expect(m.error()).toBeNull();
  expect(m.busy()).toBe(false);
});

test('setHistory loads history and clears error/live', () => {
  const m = new ChatModel();
  const hist = [
    {
      id: 1,
      role: 'user',
      content: 'witam',
      toolCalls: null,
      toolCallId: null,
      toolName: null,
      isError: 0,
      timestamp: 1,
      cancelled: false,
      reasoning: null,
      reasoningMs: null,
      model: null,
      attachments: [],
      stats: null,
      checkpoint: null,
    },
    {
      id: 2,
      role: 'assistant',
      content: 'czesc',
      toolCalls: null,
      toolCallId: null,
      toolName: null,
      isError: 0,
      timestamp: 2,
      cancelled: false,
      reasoning: null,
      reasoningMs: null,
      model: null,
      attachments: [],
      stats: null,
      checkpoint: null,
    },
  ];
  m.onFail('cos poszlo nie tak');
  m.onDelta('partial');
  m.setHistory(hist);
  expect(m.messages()).toHaveLength(2);
  expect(m.error()).toBeNull();
  expect(m.live()).toBe('');
});

test('push adds a message and returns it', () => {
  const m = new ChatModel();
  const added = m.push('user', 'ping');
  expect(m.messages()).toHaveLength(1);
  expect(m.messages()[m.messages().length - 1]).toBe(added);
  expect(added.role).toBe('user');
  expect(added.content).toBe('ping');
});

test('deltas accumulate live text, done finalizes and clears live', () => {
  const m = new ChatModel();
  m.onDelta('cze');
  m.onDelta('sc');
  expect(m.live()).toBe('czesc');
  expect(m.busy()).toBe(true);
  m.onDelta(' gotowe');
  expect(m.live()).toBe('czesc gotowe');
  expect(m.error()).toBeNull();
  m.onDone('conca gotowe (gotowe)');
  expect(m.messages()).toHaveLength(1);
  expect(m.messages()[m.messages().length - 1].role).toBe('assistant');
  expect(m.messages()[m.messages().length - 1].content).toBe('conca gotowe (gotowe)');
  expect(m.live()).toBe('');
  expect(m.busy()).toBe(false);
});

test('error sets message and keeps partial live text in history', () => {
  const m = new ChatModel();
  m.onDelta('partial');
  m.onFail('blad 500');
  expect(m.error()).toBe('blad 500');
  expect(m.busy()).toBe(false);
  expect(m.messages()).toHaveLength(1);
  expect(m.messages()[m.messages().length - 1].role).toBe('assistant');
  expect(m.messages()[m.messages().length - 1].content).toBe('partial');
});

test('reset clears everything', () => {
  const m = new ChatModel();
  m.push('user', 'x');
  m.onDelta('y');
  m.onFail('error');
  m.reset();
  expect(m.messages()).toEqual([]);
  expect(m.live()).toBe('');
  expect(m.error()).toBeNull();
  expect(m.busy()).toBe(false);
});

test('onDone z cancelled zachowuje częściowy tekst oznaczony jako przerwany', () => {
  const m = new ChatModel();
  m.onDelta('Częściowa odp');
  m.onDone('Częściowa odp', true);
  const last = m.messages().at(-1)!;
  expect(last.role).toBe('assistant');
  expect(last.content).toBe('Częściowa odp');
  expect(last.cancelled).toBe(true);
  expect(m.live()).toBe('');
  expect(m.busy()).toBe(false);
});

test('onDone z cancelled bez tekstu nie dodaje pustej wiadomości', () => {
  const m = new ChatModel();
  m.push('user', 'pytanie');
  m.onDone('', true);
  expect(m.messages()).toHaveLength(1);
  expect(m.busy()).toBe(false);
});

test('zwykłe onDone nie jest oznaczone jako przerwane', () => {
  const m = new ChatModel();
  m.onDone('pełna odpowiedź');
  expect(m.messages().at(-1)!.cancelled).toBe(false);
});

test('onReasoning zbiera rozumowanie na żywo i oznacza model jako zajęty', () => {
  const m = new ChatModel();
  m.onReasoning('Sprawdzam ');
  m.onReasoning('plan.');
  expect(m.liveReasoning()).toBe('Sprawdzam plan.');
  expect(m.busy()).toBe(true);
  expect(m.live()).toBe('');
});

test('onDone zapisuje rozumowanie przy wiadomości i czyści stan na żywo', () => {
  const m = new ChatModel();
  m.onReasoning('myślę');
  m.onDelta('wynik');
  m.onDone('wynik', false, 'myślę', 2500);
  const last = m.messages().at(-1)!;
  expect(last.reasoning).toBe('myślę');
  expect(last.reasoningMs).toBe(2500);
  expect(m.liveReasoning()).toBe('');
});

test('przerwanie w trakcie rozumowania bez odpowiedzi zachowuje rozumowanie', () => {
  const m = new ChatModel();
  m.onReasoning('zaczynam');
  m.onDone('', true, 'zaczynam', 800);
  const last = m.messages().at(-1)!;
  expect(last.content).toBe('');
  expect(last.reasoning).toBe('zaczynam');
  expect(last.cancelled).toBe(true);
});

test('onAgentTool aktualizuje kartę narzędzia po callId i zna bieżący krok', () => {
  const m = new ChatModel();
  const base = {
    sessionId: 's1',
    callId: 'c1',
    name: 'read_file',
    arguments: '{}',
    reason: null,
    output: null,
    durationMs: null,
    step: 1,
    maxSteps: 8,
    preview: null,
  };
  m.onAgentTool({ ...base, status: 'running' });
  m.onAgentTool({ ...base, status: 'done', output: 'ok', durationMs: 12 });
  m.onAgentTool({ ...base, callId: 'c2', status: 'running', step: 2 });
  expect(m.liveTools().map((t) => [t.callId, t.status])).toEqual([
    ['c1', 'done'],
    ['c2', 'running'],
  ]);
  expect(m.step()).toEqual({ step: 2, maxSteps: 8 });
  expect(m.busy()).toBe(true);
  m.reset();
  expect(m.liveTools()).toEqual([]);
  expect(m.step()).toBeNull();
});

test('ostrzeżenia agenta są widoczne do końca odpowiedzi', () => {
  const m = new ChatModel();
  m.onAgentNotice('MCP — „github”: transport SSE nie jest jeszcze obsługiwany w trybie agenta.');
  expect(m.notices()).toHaveLength(1);
  m.onDone('ok');
  expect(m.notices()).toEqual([]);
});

describe('czekanie po narzędziu agenta', () => {
  const tool = (callId: string, status: string) => ({
    sessionId: 's',
    callId,
    name: 'read_file',
    arguments: '{}',
    status,
    reason: null,
    output: 'x',
    durationMs: 1,
    step: 1,
    maxSteps: 0,
    preview: null,
  });

  it('waitingTool = ostatnie zakończone narzędzie, dopóki model nic nie napisał po nim', () => {
    const m = new ChatModel();
    m.onDelta('Sprawdzę plik.');
    expect(m.waitingTool()).toBeNull();
    m.onAgentTool(tool('c1', 'running'));
    expect(m.waitingTool(), 'still running').toBeNull();
    m.onAgentTool(tool('c1', 'done'));
    expect(m.waitingTool()?.callId).toBe('c1');
    m.onReasoning('hmm');
    expect(m.waitingTool(), 'the model is thinking about it').toBeNull();
    m.onAgentTool(tool('c2', 'done'));
    expect(m.waitingTool()?.callId).toBe('c2');
    m.onDelta('Plik ma');
    expect(m.waitingTool(), 'the model writes').toBeNull();
    m.onAgentTool(tool('c3', 'done'));
    m.onDone('koniec');
    expect(m.waitingTool()).toBeNull();
  });
});

describe('liveSegments — the reply in flight keeps the order of thinking, text and tools', () => {
  const tool = (callId: string, status: string, step = 1) => ({
    sessionId: 's1',
    callId,
    name: 'web_search',
    arguments: '{}',
    status,
    reason: null,
    output: null,
    durationMs: null,
    step,
    maxSteps: 0,
    preview: null,
  });

  it('cuts reasoning and text where each tool call came in', () => {
    const m = new ChatModel();
    m.onReasoning('Najpierw szukam. ');
    m.onDelta('Szukam.');
    m.onAgentTool(tool('c1', 'running'));
    m.onAgentTool(tool('c2', 'running'));
    m.onAgentTool(tool('c1', 'done'));
    m.onReasoning('Mało wyników, czytam stronę. ');
    m.onAgentTool(tool('c3', 'running', 2));
    m.onReasoning('Mam to.');
    m.onDelta(' Gotowe.');

    const segs = m.liveSegments();
    expect(segs.map((s) => [s.reasoning, s.text, s.tools.map((t) => t.callId)])).toEqual([
      ['Najpierw szukam. ', 'Szukam.', ['c1', 'c2']],
      ['Mało wyników, czytam stronę. ', '', ['c3']],
      ['Mam to.', ' Gotowe.', []],
    ]);
    expect(segs[0].tools[0].status, 'a card follows its updates').toBe('done');
  });

  it('is one segment without tools and empty after the reply', () => {
    const m = new ChatModel();
    m.onReasoning('myślę');
    m.onDelta('odpowiedź');
    expect(m.liveSegments()).toEqual([{ reasoning: 'myślę', text: 'odpowiedź', tools: [] }]);
    m.onDone('odpowiedź');
    expect(m.liveSegments()).toEqual([]);
  });
});

describe('replay — coming back to a reply still running keeps its order', () => {
  const card = (callId: string) => ({
    sessionId: 's1',
    callId,
    name: 'web_search',
    arguments: '{}',
    status: 'done',
    reason: null,
    output: null,
    durationMs: null,
    step: 1,
    maxSteps: 0,
    preview: null,
  });

  it('puts each card back where it came in', () => {
    const m = new ChatModel();
    const at = new Map([
      ['c1', { live: 0, reasoning: 5 }],
      ['c2', { live: 3, reasoning: 9 }],
    ]);
    m.replay({ text: 'abcdef', reasoning: 'Szukam dalej' }, at, [card('c1'), card('c2')]);
    expect(
      m.liveSegments().map((s) => [s.reasoning, s.text, s.tools.map((t) => t.callId)]),
    ).toEqual([
      ['Szuka', '', ['c1']],
      ['m da', 'abc', ['c2']],
      ['lej', 'def', []],
    ]);
    expect(m.live()).toBe('abcdef');
    expect(m.liveReasoning()).toBe('Szukam dalej');
  });

  it('a card with no known place goes after what was written so far', () => {
    const m = new ChatModel();
    m.replay({ text: '', reasoning: 'myślę' }, new Map(), [card('c1')]);
    expect(m.liveSegments().map((s) => [s.reasoning, s.tools.length])).toEqual([['myślę', 1]]);
  });
});

test('koniec zwykłej odpowiedzi nadaje lokalnym wiadomościom ID z bazy (Rozgałęź zaraz po odpowiedzi)', () => {
  const m = new ChatModel();
  m.push('user', 'pytanie');
  m.onDone('odpowiedź', false, null, null, 'mock-b', null, { questionId: 41, messageId: 42 });
  expect(m.messages().map((x) => [x.role, x.id, x.model])).toEqual([
    ['user', 41, null],
    ['assistant', 42, 'mock-b'],
  ]);
});
