import { Component, effect, signal, untracked } from '@angular/core';
import { CommonModule } from '@angular/common';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import type { Session } from '../../core/types';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { SessionsModel } from './sessions.model';

@Component({
  selector: 'app-sessions',
  standalone: true,
  imports: [CommonModule, ConfirmDialogComponent],
  templateUrl: './sessions.component.html',
  styleUrl: './sessions.component.scss',
})
export class SessionsComponent {
  readonly model = new SessionsModel();
  /** Session waiting for the user's confirmation in the delete dialog. */
  readonly pendingDelete = signal<Session | null>(null);

  constructor(
    private readonly tauri: TauriService,
    private readonly state: AppState,
  ) {
    // A session started from the chat (first message without a session). Only `newSession`
    // is tracked: reading the list here would re-add the session after it gets deleted.
    effect(() => {
      const created = this.state.newSession();
      if (!created) return;
      untracked(() => {
        if (this.model.list().some(s => s.id === created.id)) return;
        this.model.set([...this.model.list(), created]);
        this.model.select(created.id);
      });
    });
  }

  async ngOnInit(): Promise<void> {
    const all = await this.tauri.listSessions();
    this.model.set(all);
    const current = this.state.sessionId();
    if (current) this.model.select(current);
  }

  async selection(id: string): Promise<void> {
    this.model.select(id);
    this.state.setSessionId(id);
  }

  async create(): Promise<void> {
    const s = await this.tauri.createSession('Nowa sesja');
    // SessionModel.set re-sorts, so plain concatenation is enough.
    this.model.set([...this.model.list(), s]);
    this.model.select(s.id);
    this.state.setSessionId(s.id);
  }

  askRemove(session: Session): void {
    this.pendingDelete.set(session);
  }

  cancelRemove(): void {
    this.pendingDelete.set(null);
  }

  async confirmRemove(): Promise<void> {
    const session = this.pendingDelete();
    this.pendingDelete.set(null);
    if (session) await this.remove(session.id);
  }

  async remove(id: string): Promise<void> {
    await this.tauri.deleteSession(id);
    this.model.remove(id);
    if (this.state.sessionId() === id) {
      this.state.setSessionId(null);
    }
  }

  deleteMessage(session: Session): string {
    return `Sesja „${session.title}” i cała jej historia zostaną trwale usunięte. Tej operacji nie można cofnąć.`;
  }

  /** Krótki format daty zgodny z makietą, np. "29 lis, 09:12". */
  fmt(ts: number): string {
    return new Date(ts).toLocaleString('pl-PL', {
      day: 'numeric',
      month: 'short',
      hour: '2-digit',
      minute: '2-digit',
    });
  }
}
