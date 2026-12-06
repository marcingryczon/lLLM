import { computed, signal } from '@angular/core';
import type { SearchHit, Session } from '../../core/types';

/**
 * Local view-model for the sessions sidebar.
 * Pure (no Tauri) so it can be unit-tested in isolation.
 *
 * Signal-based on purpose: the app runs zoneless (Angular 22 default),
 * so only signal writes schedule change detection.
 */
/** Lower case without diacritics, so "zazolc" finds "Zażółć". */
export function foldText(text: string): string {
  return text
    .toLocaleLowerCase('pl-PL')
    .replace(/ł/g, 'l')
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '')
    .trim();
}

export class SessionsModel {
  private readonly _list = signal<Session[]>([]);
  private readonly _selectedId = signal<string | null>(null);
  private readonly _query = signal('');
  /** Sessions whose messages match the query (from the backend), for that query. */
  private readonly _contentMatches = signal<{ query: string; hits: ReadonlyMap<string, SearchHit> }>({ query: '', hits: new Map() });
  /** Backend hits for the current query (older answers ignored). */
  private readonly currentHits = computed(() => {
    const content = this._contentMatches();
    return this._query().trim() && content.query === this._query() ? content.hits : new Map<string, SearchHit>();
  });

  readonly query = this._query.asReadonly();
  /** Sessions whose title matches the search box. */
  readonly filtered = computed(() => {
    const q = foldText(this._query());
    const list = this._list();
    if (!q) return list;
    const byContent = this.currentHits();
    return list.filter(s => foldText(s.title).includes(q) || byContent.has(s.id));
  });

  readonly list = this._list.asReadonly();
  readonly selectedId = this._selectedId.asReadonly();
  readonly selected = computed(
    () => this._list().find((s) => s.id === this._selectedId()) ?? null,
  );

  /** Replace the list, re-sorted by recency (desc). */
  set(sessions: Session[]): void {
    this._list.set(
      [...sessions].sort((a, b) => b.updatedAt - a.updatedAt),
    );
    if (
      this._selectedId() &&
      !this._list().some((s) => s.id === this._selectedId())
    ) {
      this._selectedId.set(null);
    }
  }

  /** A session got new activity — bump its recency. */
  touch(id: string, updatedAt: number): void {
    this._list.update((list) =>
      list
        .map((s) =>
          s.id === id
            ? { ...s, updatedAt: Math.max(s.updatedAt, updatedAt) }
            : s,
        )
        .sort((a, b) => b.updatedAt - a.updatedAt),
    );
  }

  select(id: string): void {
    this._selectedId.set(
      this._list().some((s) => s.id === id) ? id : null,
    );
  }

  remove(id: string): void {
    this._list.update((list) => list.filter((s) => s.id !== id));
    if (this._selectedId() === id) this._selectedId.set(null);
  }

  setQuery(query: string): void {
    this._query.set(query);
  }

  /** Backend search results; ignored when the query has changed since. */
  setContentMatches(query: string, hits: readonly SearchHit[]): void {
    this._contentMatches.set({ query, hits: new Map(hits.map(h => [h.sessionId, h])) });
  }

  /** Where the session matched the current query (null = title only, or no search). */
  hitFor(id: string): SearchHit | null {
    return this.currentHits().get(id) ?? null;
  }

  /** Fields changed elsewhere (agent mode, model) of one session. */
  patch(id: string, patch: Partial<Session>): void {
    this._list.update(list => list.map(s => (s.id === id ? { ...s, ...patch } : s)));
  }

  setProject(id: string, projectDir: string | null): void {
    this._list.update(list => list.map(s => (s.id === id ? { ...s, projectDir } : s)));
  }

  rename(id: string, title: string): void {
    this._list.update(list => list.map(s => (s.id === id ? { ...s, title } : s)));
  }
}
