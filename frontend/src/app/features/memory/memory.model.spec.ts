import { expect, test, vi } from 'vitest';
import { MemoryModel } from './memory.model';
import type { MemoryEntry } from '../../core/types';

const entry = (id: string, title: string, content: string, updatedMs = 1): MemoryEntry => ({
  id,
  title,
  content,
  updatedMs,
});

function fakeTauri(list: MemoryEntry[]) {
  let entries = [...list];
  return {
    listMemories: vi.fn(async () => [...entries]),
    createMemory: vi.fn(async (title: string, content: string) => {
      const e = entry('nowy', title, content, 9);
      entries = [e, ...entries];
      return e;
    }),
    updateMemory: vi.fn(async (id: string, title: string, content: string) => {
      const e = entry(id, title, content, 9);
      entries = [e, ...entries.filter((x) => x.id !== id)];
      return e;
    }),
    deleteMemory: vi.fn(async (id: string) => {
      entries = entries.filter((x) => x.id !== id);
    }),
  };
}

test('wczytanie pokazuje wpisy i otwiera pierwszy w edytorze', async () => {
  const m = new MemoryModel(
    fakeTauri([entry('kot', 'Kot', 'Filemon'), entry('pies', 'Pies', 'Burek')]) as never,
  );
  await m.load();
  expect(m.entries().map((e) => e.id)).toEqual(['kot', 'pies']);
  expect(m.selectedId()).toBe('kot');
  expect(m.draft()).toEqual({ title: 'Kot', content: 'Filemon' });
  expect(m.dirty()).toBe(false);
});

test('edycja i zapis zmieniają wpis; bez zmian nie ma czego zapisać', async () => {
  const t = fakeTauri([entry('kot', 'Kot', 'Filemon')]);
  const m = new MemoryModel(t as never);
  await m.load();
  m.edit({ content: 'Filemon, rudy' });
  expect(m.dirty()).toBe(true);
  await m.save();
  expect(t.updateMemory).toHaveBeenCalledWith('kot', 'Kot', 'Filemon, rudy');
  expect(m.entries()[0].content).toBe('Filemon, rudy');
  expect(m.dirty()).toBe(false);
});

test('nowy wpis: pusty szkic, zapis tworzy plik i go zaznacza', async () => {
  const t = fakeTauri([entry('kot', 'Kot', 'Filemon')]);
  const m = new MemoryModel(t as never);
  await m.load();
  m.startNew();
  expect(m.selectedId()).toBeNull();
  expect(m.draft()).toEqual({ title: '', content: '' });
  m.edit({ title: 'Projekt', content: 'lLLM' });
  await m.save();
  expect(t.createMemory).toHaveBeenCalledWith('Projekt', 'lLLM');
  expect(m.selectedId()).toBe('nowy');
});

test('usunięcie zaznacza następny wpis; błąd backendu trafia do komunikatu', async () => {
  const t = fakeTauri([entry('kot', 'Kot', 'Filemon'), entry('pies', 'Pies', 'Burek')]);
  const m = new MemoryModel(t as never);
  await m.load();
  await m.remove();
  expect(t.deleteMemory).toHaveBeenCalledWith('kot');
  expect(m.entries().map((e) => e.id)).toEqual(['pies']);
  expect(m.selectedId()).toBe('pies');

  t.updateMemory.mockRejectedValueOnce('Wpis pamięci jest pusty.');
  m.edit({ content: ' ' });
  await m.save();
  expect(m.error()).toBe('Wpis pamięci jest pusty.');
});
