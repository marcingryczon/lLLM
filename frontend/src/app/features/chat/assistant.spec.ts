import { expect, test } from 'vitest';
import { assistantLine } from './assistant';

test('linia asystenta w menu: model (pusty = model rozmowy) · tryb agenta', () => {
  expect(
    assistantLine({ id: 'a', name: 'A', prompt: '', model: 'Qwen3-Coder-30B', agent: true }),
  ).toBe('Qwen3-Coder-30B · agent');
  expect(assistantLine({ id: 'a', name: 'A', prompt: '', model: ' ', agent: false })).toBe(
    'model rozmowy · bez agenta',
  );
  expect(assistantLine({ id: 'a', name: 'A', prompt: '', model: '' })).toBe(
    'model rozmowy · tryb rozmowy',
  );
});
