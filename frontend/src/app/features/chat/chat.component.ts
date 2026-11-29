import { Component, DestroyRef, effect, signal } from '@angular/core';
import { CommonModule } from '@angular/common';
import { TauriService } from '../../core/tauri.service';
import { MarkdownService } from '../../core/markdown.service';
import { AppState } from '../../core/app-state';
import { ChatModel } from '../../core/chat.model';
import { UnlistenFn } from '@tauri-apps/api/event';
import type { Message } from '../../core/types';

/**
 * Chat view (per selected session): history from backend, streaming reply
 * from Tauri events, markdown bubbles + composer.
 */
@Component({
  imports: [CommonModule],
  selector: 'app-chat',
  templateUrl: './chat.component.html',
  styleUrl: './chat.component.scss',
  host: { '(document:keydown.escape)': 'onEscape()' },
})
export class ChatComponent {
  readonly chat = new ChatModel();
  readonly textInput = signal('');
  readonly awaiting = signal(false);
  /** Stop requested; waiting for the backend's `chat/done` (cancelled). */
  readonly stopping = signal(false);
  private unlistens: UnlistenFn[] = [];

  constructor(
    private readonly tauri: TauriService,
    private readonly state: AppState,
    private readonly markdown: MarkdownService,
    private readonly destroyRef: DestroyRef,
  ) {
    void this.listen();
    effect(() => {
      const sid = this.state.sessionId();
      if (sid) {
        void this.load(sid);
      } else {
        this.chat.reset();
      }
    });
  }

  canSend(): boolean {
    return (
      this.state.sessionId() !== null &&
      this.textInput().trim().length > 0 &&
      !this.awaiting()
    );
  }

  async load(sessionId: string): Promise<void> {
    try {
      const messages = await this.tauri.getMessages(sessionId);
      this.chat.setHistory(messages);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  async send(): Promise<void> {
    const text = this.textInput().trim();
    const sessionId = this.state.sessionId();
    if (!sessionId || !text || this.awaiting()) return;

    this.chat.push('user', text);
    this.textInput.set('');
    this.awaiting.set(true);
    try {
      await this.tauri.chatStream({
        sessionId,
        message: text,
        model: this.state.model(),
      });
    } catch (e) {
      this.chat.onFail(String(e));
      this.finishReply();
    }
  }

  /** "Zatrzymaj" / Esc: asks the backend to stop the running reply. */
  async stop(): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId || !this.awaiting() || this.stopping()) return;
    this.stopping.set(true);
    try {
      await this.tauri.cancelChat(sessionId);
    } catch (e) {
      this.stopping.set(false);
      this.chat.onFail(String(e));
    }
  }

  onEscape(): void {
    void this.stop();
  }

  private finishReply(): void {
    this.awaiting.set(false);
    this.stopping.set(false);
  }

  private async listen(): Promise<void> {
    const [onChunk, onDone, onError] = [
      this.tauri.onChunk(p => this.chat.onDelta(p.delta)),
      this.tauri.onDone(p => {
        this.chat.onDone(p.fullText, p.cancelled);
        this.finishReply();
      }),
      this.tauri.onError(p => {
        this.chat.onFail(p.message);
        this.finishReply();
      }),
    ];
    const fns = await Promise.all([onChunk, onDone, onError]);
    this.unlistens.push(...fns);
    this.destroyRef.onDestroy(() => {
      this.unlistens.forEach(u => u());
    });
  }

  render(markdownText: string): string {
    return this.markdown.render(markdownText);
  }

  /** Polish role names for the bubble label, as in the mockups. */
  roleLabel(m: Message): string {
    if (m.role === 'tool') {
      return m.toolName ?? 'narzędzie';
    }
    switch (m.role) {
      case 'user':
        return 'Użytkownik';
      case 'assistant':
        return 'Asystent';
      default:
        return m.role;
    }
  }

  /**
   * Copy button for rendered code panels. The buttons are injected through
   * [innerHTML], so Angular bindings cannot reach them — we delegate
   * clicks on the feed container instead.
   */
  onFeedClick(event: Event): void {
    const target = event.target as HTMLElement | null;
    const btn = target?.closest?.('button.code-copy') as HTMLButtonElement | null;
    if (!btn) {
      return;
    }
    const codeEl = btn.closest('.code-block')?.querySelector('pre code');
    const text = codeEl?.textContent ?? '';
    if (navigator.clipboard) {
      void navigator.clipboard.writeText(text).catch(() => {});
    }
    btn.setAttribute('aria-label', 'Skopiowano');
    window.setTimeout(() => btn.setAttribute('aria-label', 'Kopiuj kod'), 1500);
  }

  onSubmit(event: Event): void {
    event.preventDefault();
    void this.send();
  }

  onInput(event: Event): void {
    const el = event.target;
    this.textInput.set(el instanceof HTMLTextAreaElement ? el.value : '');
  }

  onEnter(event: Event): void {
    if (event instanceof KeyboardEvent) {
      if (event.shiftKey) return;
      event.preventDefault();
      void this.send();
    }
  }
}