import { signal } from '@angular/core';
import type { AppState } from '../../core/app-state';
import type { TauriService } from '../../core/tauri.service';
import type { FileChange, Message } from '../../core/types';

/** Callbacks of `app-file-changes` for one reply. */
interface Reverters {
  hunk: (path: string, header: string) => Promise<FileChange>;
  file: (path: string) => Promise<FileChange>;
}

/** "Pokaż zmiany" under agent replies: files changed by each reply, and taking changes back. */
export class ChangesModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
    private readonly fail: (message: string) => void,
  ) {}

  /** Replies whose file changes are shown ("Pokaż zmiany") and what was read for them. */
  readonly open = signal<ReadonlySet<number>>(new Set());
  readonly files = signal<ReadonlyMap<number, FileChange[]>>(new Map());

  async toggle(m: Message): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!m.checkpoint || !sessionId) return;
    if (this.open().has(m.id)) {
      this.open.update((s) => new Set([...s].filter((id) => id !== m.id)));
      return;
    }
    try {
      // Read again on every open: the files may have changed since.
      const list = await this.tauri.checkpointChanges(sessionId, m.checkpoint.id);
      this.files.update((x) => new Map(x).set(m.id, list));
      this.open.update((s) => new Set(s).add(m.id));
    } catch (e) {
      this.fail(String(e));
    }
  }

  private readonly reverterCache = new Map<number, Reverters>();

  /**
   * "Cofnij" / "Cofnij plik" in "Pokaż zmiany" of reply `m` (one pair per message, so the inputs
   * stay the same objects). A refused revert (the file changed since) reads the list again.
   */
  reverters(m: Message): Reverters {
    let r = this.reverterCache.get(m.id);
    if (!r) {
      const sessionId = this.state.sessionId() ?? '';
      const checkpoint = m.checkpoint?.id ?? '';
      const refreshOnError = async <T>(call: Promise<T>): Promise<T> => {
        try {
          return await call;
        } catch (e) {
          try {
            const list = await this.tauri.checkpointChanges(sessionId, checkpoint);
            this.files.update((x) => new Map(x).set(m.id, list));
          } catch {
            // the error below says enough
          }
          throw e;
        }
      };
      r = {
        hunk: (path, header) =>
          refreshOnError(this.tauri.revertHunk(sessionId, checkpoint, path, header)),
        file: (path) => refreshOnError(this.tauri.revertFile(sessionId, checkpoint, path)),
      };
      this.reverterCache.set(m.id, r);
    }
    return r;
  }
}
