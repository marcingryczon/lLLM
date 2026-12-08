import { expect, test } from 'vitest';
import { contextUsed, shortTokens, statsLabel } from './stats';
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
