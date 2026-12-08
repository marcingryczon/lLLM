import { expect, test } from 'vitest';
import { DEFAULT_EFFORTS, effortLabel, effortLevels } from './effort';

test('poziomy myślenia: pierwsza pasująca lista modelu (wzorzec z *, bez wielkości liter), inaczej domyślne', () => {
  const lists = [
    { model: 'GPT-OSS*', levels: ['low', 'medium', 'high'] },
    { model: '*qwen*', levels: ['none', 'high'] },
  ];
  expect(effortLevels(lists, 'gpt-oss-20b')).toEqual(['low', 'medium', 'high']);
  expect(effortLevels(lists, 'Qwen3.8-27B')).toEqual(['none', 'high']);
  expect(effortLevels(lists, 'gemma-4')).toEqual(DEFAULT_EFFORTS);
  expect(effortLevels([], 'x')).toEqual(['none', 'low', 'medium', 'high']);
  expect(effortLevels([{ model: 'a.b', levels: ['low'] }], 'axb')).toEqual(DEFAULT_EFFORTS);
});

test('nazwy poziomów po polsku, nieznane bez zmian', () => {
  expect(['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max'].map(effortLabel)).toEqual([
    'wyłączone',
    'minimalne',
    'niskie',
    'średnie',
    'wysokie',
    'bardzo wysokie',
    'max',
  ]);
});
