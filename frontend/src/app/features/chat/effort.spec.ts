import { expect, test } from 'vitest';
import { DEFAULT_EFFORTS, effortLabel, effortLevels, familyEfforts } from './effort';

test('poziomy myślenia: pierwsza pasująca lista modelu (wzorzec z *, bez wielkości liter), inaczej domyślne', () => {
  const lists = [
    { model: 'GPT-OSS*', levels: ['low', 'medium', 'high'] },
    { model: '*qwen*', levels: ['none', 'high'] },
  ];
  expect(effortLevels(lists, 'gpt-oss-20b')).toEqual(['low', 'medium', 'high']);
  expect(effortLevels(lists, 'Qwen3.8-27B')).toEqual(['none', 'high']);
  expect(effortLevels(lists, 'gemma-3')).toEqual(DEFAULT_EFFORTS);
  expect(effortLevels([], 'x')).toEqual(['none', 'low', 'medium', 'high']);
  expect(effortLevels([{ model: 'a.b', levels: ['low'] }], 'axb')).toEqual(DEFAULT_EFFORTS);
});

test('poziomy są pokazywane tak, jak je wpisano (nieprzetłumaczone)', () => {
  expect(['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max'].map(effortLabel)).toEqual([
    'none',
    'minimal',
    'low',
    'medium',
    'high',
    'xhigh',
    'max',
  ]);
});

// The same names as `model_family::tests` and `config::tests` in Rust: both sides must agree.
test('znane rodziny mają własne poziomy, chyba że użytkownik ustawił listę', () => {
  expect(effortLevels([], 'Qwen/Qwen4-35B-A3B')).toEqual(['none', 'low', 'high', 'xhigh']);
  for (const name of [
    'Qwen/Qwen3.6-35B-A3B',
    'qwen3.5-27b-exl3',
    'Qwen3-8B',
    'unsloth_Qwen3.6-27B-GGUF',
  ]) {
    expect(effortLevels([], name)).toEqual(['none']);
  }
  for (const name of [
    'Qwen3-Coder-30B-A3B-Instruct',
    'Qwen3-235B-A22B-Instruct-2507',
    'qwen3-30b-a3b-thinking-2507',
  ]) {
    expect(effortLevels([], name)).toEqual([]);
  }
  for (const name of [
    'gemma-3-27b-it',
    'gpt-oss-120b',
    'Llama-3.3-70B',
    'Qwen2.5-Coder-32B',
    'QwQ-32B',
  ]) {
    expect(effortLevels([], name)).toEqual(DEFAULT_EFFORTS);
  }
  expect(effortLevels([{ model: 'qwen4*', levels: ['high'] }], 'Qwen4-35B-A3B')).toEqual(['high']);
});

test('Gemma 4: myślenie jako przełącznik (none / on), starsze Gemmy jak każdy inny model', () => {
  for (const name of ['gemma-4-31b-it', 'google/gemma-4-12b', 'Gemma4-12B', 'gemma 4 27b']) {
    expect(familyEfforts(name), name).toEqual(['none', 'on']);
  }
  for (const name of ['gemma-3-27b-it', 'gemma3', 'codegemma-7b']) {
    expect(familyEfforts(name), name).toBeUndefined();
  }
});
