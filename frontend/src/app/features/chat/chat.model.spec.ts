import { expect, test } from 'vitest';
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
    { id: 1, role: 'user', content: 'witam', toolCalls: null, toolCallId: null, toolName: null, isError: 0, timestamp: 1, cancelled: false },
    { id: 2, role: 'assistant', content: 'czesc', toolCalls: null, toolCallId: null, toolName: null, isError: 0, timestamp: 2, cancelled: false },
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
