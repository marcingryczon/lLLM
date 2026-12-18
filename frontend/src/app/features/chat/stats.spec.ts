import { expect, test } from 'vitest';
import { contextUsage, contextUsed, shortTokens, statsLabel } from './stats';
import type { Message } from '../../core/types';

test('statystyki odpowiedzi: tokeny, szybkość i czas do pierwszego tokenu', () => {
  expect(
    statsLabel({
      promptTokens: 900,
      completionTokens: 1234,
      firstTokenMs: 820,
      genMs: 29_300,
      hitLimit: false,
    }),
  ).toBe('1234 tokeny · 42,1 tok/s · 1. token po 0,8 s');
  expect(
    statsLabel({
      promptTokens: null,
      completionTokens: null,
      firstTokenMs: 1500,
      genMs: 2000,
      hitLimit: false,
    }),
  ).toBe('1. token po 1,5 s');
  expect(
    statsLabel({
      promptTokens: 5,
      completionTokens: 1,
      firstTokenMs: null,
      genMs: null,
      hitLimit: false,
    }),
  ).toBe('1 token');
  expect(statsLabel(null)).toBe('');
});

test('zajęty kontekst = prompt + odpowiedź ostatniej odpowiedzi z licznikami', () => {
  const m = (stats: Message['stats']) => ({ role: 'assistant', stats }) as Message;
  expect(contextUsed([])).toBeNull();
  expect(
    contextUsed([
      m({
        promptTokens: 100,
        completionTokens: 10,
        firstTokenMs: null,
        genMs: null,
        hitLimit: false,
      }),
      m(null),
      m({
        promptTokens: 1200,
        completionTokens: 40,
        firstTokenMs: null,
        genMs: null,
        hitLimit: false,
      }),
      { role: 'user', stats: null } as Message,
    ]),
  ).toBe(1240);
});

test('krótki zapis tokenów w mierniku kontekstu: 1,2k · 11k · 262k · 1,2M', () => {
  expect(shortTokens(940)).toBe('940');
  expect(shortTokens(1240)).toBe('1,2k');
  expect(shortTokens(10654)).toBe('11k');
  expect(shortTokens(32768)).toBe('33k');
  expect(shortTokens(262144)).toBe('262k');
  expect(shortTokens(1_200_000)).toBe('1,2M');
});

const usage = (prompt: number, completion: number) => ({
  promptTokens: prompt,
  completionTokens: completion,
  firstTokenMs: null,
  genMs: null,
  hitLimit: false,
});
const row = (id: number, role: string, content: string, stats: Message['stats'] = null, at = id) =>
  ({ id, role, content, stats, timestamp: at, toolCalls: null }) as Message;

test('licznik kontekstu: dokładna liczba z serwera, gdy nic po niej nie doszło', () => {
  expect(contextUsage([], null, null)).toBeNull();
  const ms = [row(1, 'user', 'pytanie'), row(2, 'assistant', 'odp', usage(1000, 40))];
  expect(contextUsage(ms, null, null)).toEqual({ tokens: 1040, approx: false });
});

test('licznik kontekstu: wiadomości po ostatnim raporcie (Stop, nowe pytanie) doliczone szacunkowo', () => {
  const ms = [
    row(1, 'user', 'pytanie'),
    row(2, 'assistant', 'odp', usage(1000, 40)),
    row(3, 'user', 'x'.repeat(300)),
    row(4, 'assistant', 'y'.repeat(30)), // stopped: no usage
  ];
  // ~3 characters per token + 4 per message (as context::estimate_tokens).
  expect(contextUsage(ms, null, null)).toEqual({ tokens: 1040 + 104 + 14, approx: true });
});

test('licznik kontekstu: po kompaktowaniu streszczone wiadomości zastępuje streszczenie', () => {
  const ms = [
    row(1, 'user', 'a'.repeat(3000)),
    row(2, 'assistant', 'b'.repeat(3000)),
    row(3, 'user', 'pytanie'),
    row(4, 'assistant', 'odp', usage(5000, 40)),
  ];
  const summary = { upto: 2, text: 's'.repeat(300), createdAt: 10 };
  expect(contextUsage(ms, summary, null)).toEqual({
    tokens: 5040 - (1004 + 1004) + 104,
    approx: true,
  });
  // A reply after the compaction already counts the summary.
  expect(contextUsage(ms, { ...summary, createdAt: 3 }, null)).toEqual({
    tokens: 5040,
    approx: false,
  });
});

test('licznik kontekstu: liczby z kroków trwającej odpowiedzi agenta mają pierwszeństwo', () => {
  const ms = [row(1, 'user', 'pytanie'), row(2, 'assistant', 'odp', usage(1000, 40))];
  expect(contextUsage(ms, null, { promptTokens: 3000, completionTokens: 25 })).toEqual({
    tokens: 3025,
    approx: false,
  });
});
