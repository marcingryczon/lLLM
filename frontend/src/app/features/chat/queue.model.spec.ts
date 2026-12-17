import { expect, test } from 'vitest';
import { MessageQueue } from './queue.model';

test('wiadomości wpisane w trakcie odpowiedzi czekają w kolejce w kolejności wysłania', () => {
  const q = new MessageQueue();
  q.add('s1', 'pierwsza');
  q.add('s1', '  druga  ');
  q.add('s1', '   ');
  expect(q.items().map((i) => i.text)).toEqual(['pierwsza', 'druga']);
  expect(q.items().every((i) => !i.steered)).toBe(true);
});

test('po odpowiedzi kolejka wysyła się jako jedna wiadomość i opróżnia', () => {
  const q = new MessageQueue();
  q.add('s1', 'popraw test');
  q.add('s1', 'i dopisz README');
  expect(q.drain('s1')).toEqual({ text: 'popraw test\n\ni dopisz README', files: [] });
  expect(q.items()).toEqual([]);
  expect(q.drain('s1')).toBeNull();
});

test('wiadomość można usunąć z kolejki', () => {
  const q = new MessageQueue();
  q.add('s1', 'a');
  q.add('s1', 'b');
  q.remove(q.items()[0].id);
  expect(q.items().map((i) => i.text)).toEqual(['b']);
});

test('sterowanie: agent przejął najstarsze wiadomości wysłane do niego — znikają z kolejki', () => {
  const q = new MessageQueue();
  const a = q.add('s1', 'użyj innego folderu', true);
  q.add('s1', 'potem zwykła');
  const c = q.add('s1', 'i jeszcze to', true);
  expect(
    q
      .items()
      .filter((i) => i.steered)
      .map((i) => i.id),
  ).toEqual([a, c]);
  q.taken('s1', 1);
  expect(q.items().map((i) => i.text)).toEqual(['potem zwykła', 'i jeszcze to']);
  // the run ended before taking the rest: everything left goes as the next message
  expect(q.drain('s1')).toEqual({ text: 'potem zwykła\n\ni jeszcze to', files: [] });
});

const file = (name: string) =>
  ({
    id: 1,
    name,
    size: 4,
    input: { name, mime: 'image/png', dataBase64: 'AAAA' },
    preview: null,
    status: 'ok',
    check: null,
    error: null,
  }) as const;

test('wiadomość w kolejce zabiera dołączone pliki; sam plik bez tekstu też czeka', () => {
  const q = new MessageQueue();
  q.add('s1', 'co jest na zdjęciu?', false, [file('a.png')]);
  q.add('s1', '', false, [file('b.png')]);
  q.add('s1', '');
  expect(q.items().map((i) => i.files.map((f) => f.name))).toEqual([['a.png'], ['b.png']]);
  expect(q.drain('s1')).toEqual({
    text: 'co jest na zdjęciu?',
    files: [file('a.png'), file('b.png')],
  });
});

test('każda rozmowa ma własną kolejkę: drain i sterowanie dotyczą tylko jej', () => {
  const q = new MessageQueue();
  q.add('s1', 'dla pierwszej');
  q.add('s2', 'dla drugiej', true);
  q.add('s1', 'do agenta pierwszej', true);
  expect(q.of('s2').map((i) => i.text)).toEqual(['dla drugiej']);
  q.taken('s1', 1);
  expect(q.of('s1').map((i) => i.text)).toEqual(['dla pierwszej']);
  expect(q.of('s2').length, 'the other agent took nothing').toBe(1);
  expect(q.drain('s1')).toEqual({ text: 'dla pierwszej', files: [] });
  expect(q.of('s2').length).toBe(1);
});

test('steer oznacza czekającą wiadomość jako wysłaną do agenta, a unsteer ją cofa', () => {
  const q = new MessageQueue();
  const id = q.add('s1', 'dopisek');
  q.steer(id);
  expect(q.of('s1')[0].steered).toBe(true);
  q.unsteer(id);
  expect(q.of('s1')[0].steered).toBe(false);
});

test('take zabiera jedną wiadomość z plikami; reszta czeka, także ta przekazana agentowi', () => {
  const q = new MessageQueue();
  q.add('s1', 'do agenta', true);
  const id = q.add('s1', 'pilne', false, [file('a.png')]);
  q.add('s2', 'inna rozmowa', true);
  expect(q.take('s1', id)).toEqual({ text: 'pilne', files: [file('a.png')] });
  // The agent it was handed to is gone: it waits like any other.
  expect(q.of('s1').map((i) => [i.text, i.steered])).toEqual([['do agenta', false]]);
  expect(q.of('s2')[0].steered).toBe(true);
  expect(q.take('s1', id)).toBeNull();
});
