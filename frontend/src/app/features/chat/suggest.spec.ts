import { expect, test } from 'vitest';
import { activeToken, applySuggestion, matchPrompts } from './suggest';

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
