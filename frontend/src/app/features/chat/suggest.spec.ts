import { expect, test } from 'vitest';
import type { KitItem } from '../../core/types';
import { activeToken, applySuggestion, kitPrompts, matchPrompts, withBuiltins } from './suggest';

test('@ w dowolnym miejscu otwiera listę plików, / tylko na początku wiadomości', () => {
  expect(activeToken('Sprawdź @src/ag', 15)).toEqual({
    kind: '@',
    query: 'src/ag',
    start: 8,
    end: 15,
  });
  expect(activeToken('@', 1)).toEqual({ kind: '@', query: '', start: 0, end: 1 });
  expect(activeToken('/rec', 4)).toEqual({ kind: '/', query: 'rec', start: 0, end: 4 });
  expect(activeToken('  /rec', 6)).toEqual({ kind: '/', query: 'rec', start: 2, end: 6 });
  expect(activeToken('a /rec', 6)).toBeNull();
  expect(activeToken('mail a@b.pl', 11)).toBeNull();
  expect(activeToken('@plik reszta', 12)).toBeNull();
  expect(activeToken('/a/b', 4)).toBeNull();
  // caret in the middle of a word: the whole word is replaced
  expect(activeToken('@src/agent.rs dalej', 4)).toEqual({
    kind: '@',
    query: 'src',
    start: 0,
    end: 13,
  });
});

test('wstawienie podmienia słowo: plik jako @ścieżka ze spacją, prompt jako jego treść', () => {
  const t = activeToken('Zobacz @ag i', 10)!;
  expect(applySuggestion('Zobacz @ag i', t, 'src/agent.rs')).toEqual({
    text: 'Zobacz @src/agent.rs  i',
    caret: 21,
  });
  const p = activeToken('/rec', 4)!;
  expect(applySuggestion('/rec', p, 'Przejrzyj kod.')).toEqual({
    text: 'Przejrzyj kod.',
    caret: 14,
  });
});

test('wbudowane komendy są po promptach użytkownika, a jego prompt o tej samej nazwie ma pierwszeństwo', () => {
  const init = { name: 'init', text: 'wbudowany', detail: 'opis' };
  const mine = { name: 'testy', text: 'a' };
  expect(withBuiltins([mine], [init])).toEqual([mine, init]);
  const own = { name: 'Init', text: 'własny' };
  expect(withBuiltins([own], [init])).toEqual([own]);
});

test('$ARGUMENTS w komendzie znika, a kursor staje w jego miejscu', () => {
  const token = activeToken('/fix', 4)!;
  expect(applySuggestion('/fix', token, 'Napraw $ARGUMENTS i przetestuj.')).toEqual({
    text: 'Napraw  i przetestuj.',
    caret: 7,
  });
});

test('komendy i skille z folderu .agents są pod „/”; wyłączone, zasady i role nie', () => {
  const item = (kind: KitItem['kind'], name: string, enabled = true): KitItem => ({
    kind,
    name,
    enabled,
    description: 'opis ' + name,
    path: `.agents/${name}.md`,
    text: kind === 'command' ? 'treść' : '',
  });
  const got = kitPrompts([
    item('rule', 'styl'),
    item('skill', 'pdf'),
    item('skill', 'sql', false),
    item('command', 'wydanie'),
    item('agent', 'recenzent'),
  ]);
  expect(got.map((p) => p.name)).toEqual(['wydanie', 'pdf']);
  expect(got[0]).toEqual({ name: 'wydanie', text: 'treść', detail: 'opis wydanie' });
  expect(got[1].text).toContain('@.agents/pdf.md ');
  expect(withBuiltins([], [...got, { name: 'PDF', text: 'x' }])).toHaveLength(2);
});

test('prompty: najpierw te, których nazwa zaczyna się od wpisanego tekstu', () => {
  const list = [
    { name: 'testy', text: 'a' },
    { name: 'recenzja', text: 'b' },
    { name: 'wyjaśnij-testy', text: 'c' },
  ];
  expect(matchPrompts(list, 'TE').map((p) => p.name)).toEqual(['testy', 'wyjaśnij-testy']);
  expect(matchPrompts(list, '')).toHaveLength(3);
  expect(matchPrompts([{ name: '', text: 'x' }], '')).toEqual([]);
});
