import { describe, expect, it } from 'vitest';
import { SessionsModel } from './sessions.model';
import { Session } from '../../core/types';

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

  it('renames a session in place', () => {
    const m = new SessionsModel();
    m.set([session('a', 'stary', 1)]);
    m.rename('a', 'nowy');
    expect(m.list()[0].title).toBe('nowy');
  });
});
