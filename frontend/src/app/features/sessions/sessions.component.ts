import { Component, DestroyRef, ElementRef, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { CommonModule } from '@angular/common';
import { TauriService } from '../../core/tauri.service';
import { AppState, folderName } from '../../core/app-state';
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
  /** Result of the last export (path or error), shown under the list. */
  readonly exportNotice = signal<string | null>(null);
  /** Session whose title is being edited inline. */
  readonly editingId = signal<string | null>(null);
  private readonly search = viewChild<ElementRef<HTMLInputElement>>('search');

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
    // Project changed from the chat composer.
    effect(() => {
      const change = this.state.projectChanged();
      if (change) untracked(() => this.model.setProject(change.sessionId, change.dir));
    });
    // Agent mode / model changed from the chat.
    effect(() => {
      const change = this.state.sessionPatch();
      if (change) untracked(() => this.model.patch(change.sessionId, change.patch));
    });
    // Conversations added by an import.
    effect(() => {
      if (this.state.sessionsReload() === 0) return;
      void this.tauri.listSessions().then(all => this.model.set(all));
    });
    // Ctrl+K in the shell.
    effect(() => {
      if (this.state.searchFocus() === 0) return;
      const input = this.search()?.nativeElement;
      input?.focus();
      input?.select();
    });
  }

  private searchTimer: ReturnType<typeof setTimeout> | undefined;

  /** Title filter at once; message contents through the backend after a short pause. */
  onSearch(query: string): void {
    this.model.setQuery(query);
    clearTimeout(this.searchTimer);
    if (!query.trim()) return;
    this.searchTimer = setTimeout(async () => {
      try {
        this.model.setContentMatches(query, await this.tauri.searchSessions(query.trim()));
      } catch {
        // title matches still work
      }
    }, 200);
  }

  startRename(session: Session): void {
    this.editingId.set(session.id);
    // The input renders on the next change detection.
    setTimeout(() => {
      const input = document.querySelector<HTMLInputElement>('.rename-input');
      input?.focus();
      input?.select();
    });
  }

  async finishRename(session: Session, value: string): Promise<void> {
    if (this.editingId() !== session.id) return;
    this.editingId.set(null);
    const title = value.trim();
    if (!title || title === session.title) return;
    await this.tauri.renameSession(session.id, title);
    this.model.rename(session.id, title);
  }

  cancelRename(): void {
    this.editingId.set(null);
  }

  private readonly destroyRef = inject(DestroyRef);

  async ngOnInit(): Promise<void> {
    void this.tauri
      .onSessionTitle(p => this.model.rename(p.sessionId, p.title))
      .then(unlisten => this.destroyRef.onDestroy(unlisten))
      .catch(() => {
        // no backend (tests without the event) — titles stay as they are
      });
    const all = await this.tauri.listSessions();
    this.model.set(all);
    const current = this.state.sessionId();
    if (current) this.model.select(current);
  }

  readonly folderName = folderName;
  /** Sessions made with "Rozgałęź" (`fork_session` names them "<title> · gałąź"). */
  isBranch(s: Session): boolean {
    return s.title.endsWith(' · gałąź');
  }

  async selection(id: string): Promise<void> {
    const hit = this.model.hitFor(id);
    // A search hit opens the conversation at the message that matched.
    this.state.focusMessage.set(hit ? { sessionId: id, messageId: hit.messageId } : null);
    this.model.select(id);
    const session = this.model.list().find(s => s.id === id);
    this.state.project.set(session?.projectDir ?? null);
    // The session works with its own model and agent mode.
    if (session?.model) this.state.setModel(session.model);
    this.state.sessionAgent.set(session?.agent ?? null);
    this.state.sessionAssistant.set(session?.assistant ?? null);
    this.state.sessionReadOnly.set(session?.readOnly ?? false);
    this.state.setSessionId(id);
  }

  async create(): Promise<void> {
    let s = await this.tauri.createSession('Nowa sesja');
    // A new session stays in the project of the chat on screen.
    const project = this.state.project();
    if (project) {
      await this.tauri.setSessionProject(s.id, project);
      s = { ...s, projectDir: project };
    }
    // SessionModel.set re-sorts, so plain concatenation is enough.
    this.model.set([...this.model.list(), s]);
    this.model.select(s.id);
    this.state.sessionAgent.set(null);
    this.state.sessionAssistant.set(null);
    this.state.sessionReadOnly.set(false);
    this.state.setSessionId(s.id);
  }

  async exportSession(session: Session): Promise<void> {
    try {
      const path = await this.tauri.exportSession(session.id);
      this.exportNotice.set(`Zapisano: ${path}`);
    } catch (e) {
      this.exportNotice.set(`Eksport nieudany: ${String(e)}`);
    }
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
