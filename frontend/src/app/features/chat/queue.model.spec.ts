import { expect, test } from 'vitest';
import { MessageQueue } from './queue.model';

test('wiadomości wpisane w trakcie odpowiedzi czekają w kolejce w kolejności wysłania', () => {
  const q = new MessageQueue();
  q.add('pierwsza');
  q.add('  druga  ');
  q.add('   ');
  expect(q.items().map((i) => i.text)).toEqual(['pierwsza', 'druga']);
  expect(q.items().every((i) => !i.steered)).toBe(true);
});

test('po odpowiedzi kolejka wysyła się jako jedna wiadomość i opróżnia', () => {
  const q = new MessageQueue();
  q.add('popraw test');
  q.add('i dopisz README');
  expect(q.drain()).toBe('popraw test\n\ni dopisz README');
  expect(q.items()).toEqual([]);
  expect(q.drain()).toBeNull();
});

test('wiadomość można usunąć z kolejki', () => {
  const q = new MessageQueue();
  q.add('a');
  q.add('b');
  q.remove(q.items()[0].id);
  expect(q.items().map((i) => i.text)).toEqual(['b']);
});

test('sterowanie: agent przejął najstarsze wiadomości wysłane do niego — znikają z kolejki', () => {
  const q = new MessageQueue();
  const a = q.add('użyj innego folderu', true);
  q.add('potem zwykła');
  const c = q.add('i jeszcze to', true);
  expect(
    q
      .items()
      .filter((i) => i.steered)
      .map((i) => i.id),
  ).toEqual([a, c]);
  q.taken(1);
  expect(q.items().map((i) => i.text)).toEqual(['potem zwykła', 'i jeszcze to']);
  // the run ended before taking the rest: everything left goes as the next message
  expect(q.drain()).toBe('potem zwykła\n\ni jeszcze to');
});
