import { expect, test } from 'vitest';
import { assistantLine } from './assistant';

test('linia asystenta w menu: model (pusty = model rozmowy) · tryb agenta', () => {
  expect(
    assistantLine({
      id: 'a',
      name: 'A',
      prompt: '',
      effort: '',
      model: 'Qwen3-Coder-30B',
      agent: true,
    }),
  ).toBe('Qwen3-Coder-30B · agent');
  expect(
    assistantLine({ id: 'a', name: 'A', prompt: '', effort: '', model: ' ', agent: false }),
  ).toBe('model rozmowy · bez agenta');
  expect(assistantLine({ id: 'a', name: 'A', prompt: '', effort: '', model: '' })).toBe(
    'model rozmowy · tryb rozmowy',
  );
  expect(
    assistantLine({
      id: 'a',
      name: 'A',
      prompt: '',
      model: 'q',
      agent: true,
      temperature: 0.2,
      effort: 'high',
    }),
  ).toBe('q · agent · temperatura 0,2 · myślenie: high');
});
