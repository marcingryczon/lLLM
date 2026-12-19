import { computed, inject, Injectable, signal } from '@angular/core';
import { AppState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';

/** "Wiedza": knowledge bases (permanent sets of documents), the one being edited and its files. */
@Injectable()
export class KnowledgeModel {
  private readonly state = inject(AppState);
  private readonly tauri = inject(TauriService);

  readonly bases = this.state.knowledgeBases;
  /** The open base (null = a new one, not created yet). */
  readonly selectedId = signal<string | null>(null);
  readonly selected = computed(() => this.bases().find((b) => b.id === this.selectedId()) ?? null);
  readonly name = signal('');
  readonly error = signal<string | null>(null);
  /** Files being read: the base and how far it is. */
  readonly reading = signal<{ id: string; done: number; total: number } | null>(null);
  readonly busy = computed(() => this.reading() !== null);

  async load(): Promise<void> {
    await this.run(async () => {
      await this.reload();
      this.select(this.bases()[0]?.id ?? null);
    });
  }

  select(id: string | null): void {
    this.selectedId.set(id);
    this.name.set(this.selected()?.name ?? '');
    this.error.set(null);
  }

  /** Creates the base or saves its new name. */
  async saveName(): Promise<void> {
    const name = this.name().trim();
    if (!name || name === this.selected()?.name) return;
    await this.run(async () => {
      const id = await this.tauri.saveKnowledgeBase(this.selectedId() ?? '', name);
      await this.reload();
      this.select(id);
    });
  }

  /** "Dodaj pliki…" / "Dodaj folder…"; a new base is created first, named by the user or by default. */
  async add(folder: boolean, defaultName: string): Promise<void> {
    if (!this.selectedId()) {
      if (!this.name().trim()) this.name.set(defaultName);
      await this.saveName();
    }
    const id = this.selectedId();
    if (id) await this.read(id, () => this.tauri.addKnowledgeFiles(id, folder));
  }

  async removeSource(path: string): Promise<void> {
    const id = this.selectedId();
    if (id) await this.read(id, () => this.tauri.removeKnowledgeSource(id, path));
  }

  async refresh(): Promise<void> {
    const id = this.selectedId();
    if (id) await this.read(id, () => this.tauri.refreshKnowledge(id));
  }

  async remove(): Promise<void> {
    const id = this.selectedId();
    if (!id) return;
    await this.run(async () => {
      await this.tauri.deleteKnowledgeBase(id);
      await this.reload();
      this.select(this.bases()[0]?.id ?? null);
    });
  }

  onProgress(p: { id: string; done: number; total: number }): void {
    if (this.reading()?.id === p.id) this.reading.set(p);
    // A refresh that ran in the background (a chat's check) ended: show the new state.
    else if (p.done === p.total) void this.run(() => this.reload());
  }

  private async read(id: string, work: () => Promise<unknown>): Promise<void> {
    if (this.busy()) return;
    this.reading.set({ id, done: 0, total: 0 });
    await this.run(async () => {
      await work();
      await this.reload();
    });
    this.reading.set(null);
  }

  private async reload(): Promise<void> {
    this.bases.set(await this.tauri.knowledgeBases());
  }

  private async run(work: () => Promise<void>): Promise<void> {
    this.error.set(null);
    try {
      await work();
    } catch (e) {
      this.error.set(String(e));
    }
  }
}
