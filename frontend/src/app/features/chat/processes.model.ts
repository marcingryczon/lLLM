import { signal } from '@angular/core';
import type { AppState } from '../../core/app-state';
import type { TauriService } from '../../core/tauri.service';
import type { ProcessInfo } from '../../core/types';

/** Background processes of the chat on screen (the "Procesy" chip). */
export class ProcessesModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
  ) {}

  /** Background processes the agent started in this session ("Procesy" chip). */
  readonly items = signal<ProcessInfo[]>([]);
  private timer: ReturnType<typeof setInterval> | null = null;

  async refresh(sid: string): Promise<void> {
    const list = await this.tauri.sessionProcesses(sid).catch(() => null);
    if (list && sid === this.state.sessionId()) this.items.set(list);
  }

  /** While the panel is open its times and last lines follow the processes. */
  onOpen(open: boolean): void {
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
    const sid = this.state.sessionId();
    if (!open || !sid) return;
    void this.refresh(sid);
    this.timer = setInterval(() => void this.refresh(sid), 2000);
  }

  async stop(id: string): Promise<void> {
    const sid = this.state.sessionId();
    if (!sid) return;
    try {
      await this.tauri.stopProcess(sid, id);
    } catch (e) {
      this.state.setError(String(e));
    }
    await this.refresh(sid);
  }

  destroy(): void {
    if (this.timer) clearInterval(this.timer);
  }
}
