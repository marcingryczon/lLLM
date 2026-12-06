import { describe, expect, it } from 'vitest';
import { SessionsModel } from './sessions.model';
import { SearchHit, Session } from '../../core/types';

function hit(sessionId: string, matched = 'indeks', count = 1): SearchHit {
  return { sessionId, messageId: 7, before: '…o ', matched, after: ' w SQLite…', count };
}

function session(id: string, title: string, updatedAt: number): Session {
  return { id, title, createdAt: updatedAt - 1000, updatedAt, projectDir: null };
}

describe('SessionsModel', () => {
  it('keeps sessions in recency order when untouched', () => {
    const m = new SessionsModel();
    m.set([
      session('a', 'a', 100),
      session('b', 'b', 200),
    ]);
    expect(m.list().map((s) => s.id)).toEqual(['b', 'a']);
  });

  it('touched sessions move to the top', () => {
    const m = new SessionsModel();
    m.set([
      session('a', 'a', 100),
      session('b', 'b', 200),
    ]);
    m.touch('a', 300);
    expect(m.list()[0].id).toBe('a');
  });

  it('removing a session drops it and the selection', () => {
    const m = new SessionsModel();
    m.set([session('a', 'a', 100)]);
    m.select('a');
    m.remove('a');
    expect(m.list()).toHaveLength(0);
    expect(m.selectedId()).toBeNull();
  });

  it('selecting keeps the known id only', () => {
    const m = new SessionsModel();
    m.set([session('a', 'a', 100)]);
    m.select('zzz');
    expect(m.selectedId()).toBeNull();
  });

  it('filters by title, ignoring case and Polish diacritics', () => {
    const m = new SessionsModel();
    m.set([session('a', 'Zażółć gęślą', 1), session('b', 'Refactor SQL', 2)]);
    m.setQuery('zazolc');
    expect(m.filtered().map(s => s.id)).toEqual(['a']);
    m.setQuery('  SQL ');
    expect(m.filtered().map(s => s.id)).toEqual(['b']);
    m.setQuery('');
    expect(m.filtered().map(s => s.id)).toEqual(['b', 'a']);
  });

  it('renames a session in place', () => {
    const m = new SessionsModel();
    m.set([session('a', 'stary', 1)]);
    m.rename('a', 'nowy');
    expect(m.list()[0].title).toBe('nowy');
  });
});

describe('SessionsModel — wyszukiwanie w treści', () => {
  it('pokazuje sesje pasujące tytułem albo treścią (z backendu)', () => {
    const m = new SessionsModel();
    m.set([session('a', 'Indeksy', 3), session('b', 'Pierogi', 2), session('c', 'Inne', 1)]);
    m.setQuery('indeks');
    m.setContentMatches('indeks', [hit('c', 'INDEKS', 3)]);
    expect(m.filtered().map(s => s.id)).toEqual(['a', 'c']);
    expect(m.hitFor('c')).toEqual(hit('c', 'INDEKS', 3));
    expect(m.hitFor('a'), 'title match only: no excerpt').toBeNull();
    // wyniki dla starego zapytania są ignorowane
    m.setQuery('pierog');
    m.setContentMatches('indeks', [hit('c')]);
    expect(m.filtered().map(s => s.id)).toEqual(['b']);
    expect(m.hitFor('c')).toBeNull();
    m.setQuery('');
    expect(m.hitFor('c'), 'no excerpts without a query').toBeNull();
  });
});
