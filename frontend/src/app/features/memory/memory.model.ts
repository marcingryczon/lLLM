import { computed, Injectable, signal } from '@angular/core';
import { TauriService } from '../../core/tauri.service';
import type { MemoryEntry } from '../../core/types';

export interface MemoryDraft {
  title: string;
  content: string;
}

const EMPTY: MemoryDraft = { title: '', content: '' };

/** The "Pamięć" view: saved entries, the one being edited and its unsaved text. */
@Injectable()
export class MemoryModel {
  readonly entries = signal<MemoryEntry[]>([]);
  /** Entry in the editor (null = a new, unsaved one). */
  readonly selectedId = signal<string | null>(null);
  readonly draft = signal<MemoryDraft>(EMPTY);
  readonly error = signal<string | null>(null);
  readonly busy = signal(false);

  readonly selected = computed(
    () => this.entries().find((e) => e.id === this.selectedId()) ?? null,
  );
  readonly dirty = computed(() => {
    const s = this.selected();
    const d = this.draft();
    return s
      ? s.title !== d.title || s.content !== d.content
      : !!(d.title.trim() || d.content.trim());
  });

  constructor(private readonly tauri: TauriService) {}

  async load(): Promise<void> {
    try {
      this.entries.set(await this.tauri.listMemories());
      const keep = this.entries().find((e) => e.id === this.selectedId());
      this.select(keep?.id ?? this.entries()[0]?.id ?? null);
    } catch (e) {
      this.error.set(String(e));
    }
  }

  select(id: string | null): void {
    const e = this.entries().find((x) => x.id === id);
    this.selectedId.set(e?.id ?? null);
    this.draft.set(e ? { title: e.title, content: e.content } : EMPTY);
    this.error.set(null);
  }

  startNew(): void {
    this.select(null);
  }

  edit(patch: Partial<MemoryDraft>): void {
    this.draft.update((d) => ({ ...d, ...patch }));
  }

  async save(): Promise<void> {
    const { title, content } = this.draft();
    const id = this.selectedId();
    this.busy.set(true);
    this.error.set(null);
    try {
      const saved = id
        ? await this.tauri.updateMemory(id, title, content)
        : await this.tauri.createMemory(title, content);
      this.entries.update((list) => [saved, ...list.filter((e) => e.id !== saved.id)]);
      this.select(saved.id);
    } catch (e) {
      this.error.set(String(e));
    } finally {
      this.busy.set(false);
    }
  }

  /** Deletes the selected entry and opens the next one. */
  async remove(): Promise<void> {
    const id = this.selectedId();
    if (!id) {
      this.select(this.entries()[0]?.id ?? null);
      return;
    }
    const list = this.entries();
    const i = list.findIndex((e) => e.id === id);
    try {
      await this.tauri.deleteMemory(id);
      const rest = list.filter((e) => e.id !== id);
      this.entries.set(rest);
      this.select(rest[Math.min(i, rest.length - 1)]?.id ?? null);
    } catch (e) {
      this.error.set(String(e));
    }
  }
}
