import { signal } from '@angular/core';
import type { SafeHtml } from '@angular/platform-browser';
import type { AppState } from '../../core/app-state';
import type { TauriService } from '../../core/tauri.service';
import type { Message, VersionInfo } from '../../core/types';
import type { CompareColumn } from '../../shared/ui/compare-dialog/compare-dialog.component';

/** What the versions need from the chat they belong to. */
export interface VersionsHost {
  busy(): boolean;
  messages(): Message[];
  host(): HTMLElement;
  load(sessionId: string): Promise<void>;
  render(markdown: string): SafeHtml;
  resend(ordinal: number, text: string | null, model?: string): Promise<void>;
  fail(message: string): void;
}

/** Versions of the last reply: switching between them and "Porównaj" with another model. */
export class VersionsModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
    private readonly chat: VersionsHost,
  ) {}

  /** "‹ 2/3 ›" under the last reply (null = only one version). */
  readonly shown = signal<VersionInfo | null>(null);

  async refresh(sessionId: string): Promise<void> {
    try {
      const v = await this.tauri.replyVersions(sessionId);
      if (sessionId === this.state.sessionId()) this.shown.set(v);
    } catch {
      this.shown.set(null);
    }
  }

  async show(index: number): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId || this.chat.busy()) return;
    try {
      const model = await this.tauri.switchReplyVersion(sessionId, index);
      // The conversation goes on with the model that wrote the shown version.
      if (model && sessionId === this.state.sessionId()) this.state.setModel(model);
      await this.chat.load(sessionId);
    } catch (e) {
      this.chat.fail(String(e));
    }
  }

  /** "Porównaj" menu under the last reply; models other than the conversation's. */
  readonly menu = signal(false);
  readonly models = signal<string[]>([]);
  /** The menu opens downward when its button is in the upper part of the window (room above is short). */
  readonly below = signal(false);
  /** "Porównanie odpowiedzi" dialog (null = closed). */
  readonly dialog = signal<{ question: string; columns: CompareColumn[] } | null>(null);

  async toggleMenu(): Promise<void> {
    const open = !this.menu();
    this.menu.set(open);
    if (!open) return;
    const btn = this.chat.host().querySelector<HTMLElement>('.compare-btn');
    this.below.set((btn?.getBoundingClientRect().top ?? Infinity) < window.innerHeight / 2);
    const current = this.state.model();
    const recent = this.state.settings()?.recentModels ?? [];
    const pick = (list: string[]) =>
      [...new Set(list)].filter((m) => m && m !== current).sort((a, b) => a.localeCompare(b));
    this.models.set(pick(recent));
    const server = await this.tauri.refreshModels().catch(() => [] as string[]);
    this.models.set(pick([...server, ...recent]));
    setTimeout(() => this.chat.host().querySelector<HTMLElement>('.compare-menu button')?.focus());
  }

  /** A new version of the last reply written by `model`; the conversation keeps its model. */
  async compareWith(model: string): Promise<void> {
    this.menu.set(false);
    const users = this.chat.messages().filter((m) => m.role === 'user');
    if (users.length) await this.chat.resend(users.length - 1, null, model);
  }

  async openDialog(): Promise<void> {
    this.menu.set(false);
    const sessionId = this.state.sessionId();
    if (!sessionId) return;
    try {
      const list = await this.tauri.replyVersionList(sessionId);
      const question =
        this.chat
          .messages()
          .filter((m) => m.role === 'user')
          .at(-1)?.content ?? '';
      if (sessionId !== this.state.sessionId() || list.length < 2) return;
      this.dialog.set({
        question,
        columns: list.map((version) => ({ version, html: this.chat.render(version.content) })),
      });
    } catch (e) {
      this.chat.fail(String(e));
    }
  }

  async pick(index: number): Promise<void> {
    this.dialog.set(null);
    await this.show(index);
  }

  /** Arrow keys / Home / End move between the items, Esc / Tab closes ("Porównaj" menu). */
  onMenuKey(event: KeyboardEvent): void {
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      const chip = (event.currentTarget as HTMLElement).parentElement?.querySelector<HTMLElement>(
        '[aria-haspopup=menu]',
      );
      this.menu.set(false);
      chip?.focus();
      return;
    }
    const items = Array.from(
      (event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>('button'),
    );
    const i = items.indexOf(document.activeElement as HTMLElement);
    const next =
      event.key === 'ArrowDown'
        ? (i + 1) % items.length
        : event.key === 'ArrowUp'
          ? (i - 1 + items.length) % items.length
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? items.length - 1
              : -1;
    if (next < 0) return;
    event.preventDefault();
    items[next].focus();
  }
}
