import { signal } from '@angular/core';
import type { AppState } from '../../core/app-state';
import { copyText } from '../../core/clipboard';
import type { TauriService } from '../../core/tauri.service';
import type { RequestEntry } from '../../core/types';

/** "Zapytanie" under a reply: what was sent to the server and what came back. */
export class InspectorModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
  ) {}

  /** Request inspector open: the session's requests (newest first); refreshed while one runs. */
  readonly entries = signal<RequestEntry[] | null>(null);
  private timer: ReturnType<typeof setTimeout> | null = null;

  async open(): Promise<void> {
    const sid = this.state.sessionId();
    if (!sid) return;
    try {
      this.entries.set(await this.tauri.requestLog(sid));
    } catch (e) {
      this.state.setError(String(e));
      return;
    }
    this.scheduleRefresh(sid);
  }

  private scheduleRefresh(sid: string): void {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    if (!this.entries()?.some((e) => !e.done)) return;
    this.timer = setTimeout(async () => {
      if (this.entries() === null) return;
      const fresh = await this.tauri.requestLog(sid).catch(() => null);
      if (fresh && this.entries() !== null) this.entries.set(fresh);
      this.scheduleRefresh(sid);
    }, 1000);
  }

  close(): void {
    this.entries.set(null);
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
  }

  copy(text: string): void {
    void copyText(text);
  }
}
