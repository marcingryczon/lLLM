import { computed, signal } from '@angular/core';
import type { Session } from '../../core/types';

/**
 * Local view-model for the sessions sidebar.
 * Pure (no Tauri) so it can be unit-tested in isolation.
 *
 * Signal-based on purpose: the app runs zoneless (Angular 22 default),
 * so only signal writes schedule change detection.
 */
export class SessionsModel {
  private readonly _list = signal<Session[]>([]);
  private readonly _selectedId = signal<string | null>(null);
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
