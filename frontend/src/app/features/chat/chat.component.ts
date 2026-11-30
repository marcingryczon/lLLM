import {
  afterEveryRender,
  Component,
  computed,
  DestroyRef,
  effect,
  ElementRef,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { Router } from '@angular/router';
import { DomSanitizer, SafeHtml } from '@angular/platform-browser';
import { copyText } from '../../core/clipboard';
import { CommonModule } from '@angular/common';
import { TauriService } from '../../core/tauri.service';
import { MarkdownService } from '../../core/markdown.service';
import { AppState } from '../../core/app-state';
import { ChatModel } from './chat.model';
import { ConnectionModel } from '../../core/connection.model';
import { ConnectionWarningComponent } from '../../shared/ui/connection-warning/connection-warning.component';
import { ErrorBannerComponent } from '../../shared/ui/error-banner/error-banner.component';
import { ReasoningBlockComponent } from '../../shared/ui/reasoning-block/reasoning-block.component';
import {
  ToolCallCardComponent,
  ToolCallStatus,
} from '../../shared/ui/tool-call-card/tool-call-card.component';
import { UnlistenFn } from '@tauri-apps/api/event';
import type { Message, ToolDecision } from '../../core/types';

/**
 * Chat view (per selected session): history from backend, streaming reply
 * from Tauri events, markdown bubbles + composer.
 */
/** Title of a session started by its first message (sidebar-sized). */
export function sessionTitle(text: string): string {
  const oneLine = text.replace(/\s+/g, ' ').trim();
  return oneLine.length <= 40 ? oneLine : oneLine.slice(0, 40).trimEnd() + '…';
}

/** How close to the end (px) still counts as "at the bottom" for auto-scrolling. */
const FOLLOW_SLACK_PX = 48;

/** The feed is scrolled to (about) its end, so new content should keep it there. */
export function isAtBottom(el: { scrollTop: number; scrollHeight: number; clientHeight: number }): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight <= FOLLOW_SLACK_PX;
}

@Component({
  imports: [
    CommonModule,
    ConnectionWarningComponent,
    ErrorBannerComponent,
    ReasoningBlockComponent,
    ToolCallCardComponent,
  ],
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
  readonly connection = inject(ConnectionModel);
  private readonly router = inject(Router, { optional: true });
  private readonly sanitizer = inject(DomSanitizer);
  /** Message whose „Kopiuj” was just clicked (shows „Skopiowano” for a moment). */
  readonly copiedId = signal<number | null>(null);
  /** Session whose reply is in flight; events of other sessions are ignored. */
  private pendingSession: string | null = null;
  /** The reply in flight comes from the agent (history is reloaded when it ends). */
  private pendingAgent = false;
  /** Session created by `send()`; its (empty) history must not be loaded over the echo. */
  private freshSession: string | null = null;

  /** Arguments of every stored tool call, by call id (for history tool cards). */
  readonly toolArgs = computed(() => {
    const args = new Map<string, string>();
    for (const m of this.chat.messages()) {
      if (!m.toolCalls) continue;
      try {
        for (const c of JSON.parse(m.toolCalls) as { id?: string; function?: { arguments?: string } }[]) {
          if (c.id) args.set(c.id, c.function?.arguments ?? '');
        }
      } catch {
        // malformed tool_calls JSON: cards just show no arguments
      }
    }
    return args;
  });
  private unlistens: UnlistenFn[] = [];
  private readonly feed = viewChild<ElementRef<HTMLElement>>('feed');
  /** Keep the newest content in view; off while the user reads earlier messages. */
  private follow = true;

  constructor(
    private readonly tauri: TauriService,
    private readonly state: AppState,
    private readonly markdown: MarkdownService,
    private readonly destroyRef: DestroyRef,
  ) {
    void this.listen();
    afterEveryRender(() => {
      const el = this.feed()?.nativeElement;
      if (el && this.follow && !isAtBottom(el)) el.scrollTo({ top: el.scrollHeight });
    });
    effect(() => {
      const sid = this.state.sessionId();
      if (sid && sid === this.freshSession) {
        // Just created for the message being sent: nothing to load, keep the echo.
        this.freshSession = null;
      } else if (sid) {
        this.follow = true;
        void this.load(sid);
      } else {
        this.chat.reset();
      }
    });
  }

  /** Without a session the first message creates one, so only text is required. */
  canSend(): boolean {
    return this.textInput().trim().length > 0 && !this.awaiting();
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
    if (!text || this.awaiting()) return;
    let sessionId = this.state.sessionId();
    if (!sessionId) {
      try {
        const session = await this.tauri.createSession(sessionTitle(text));
        this.freshSession = session.id;
        this.state.addSession(session);
        this.state.setSessionId(session.id);
        sessionId = session.id;
      } catch (e) {
        this.chat.onFail(String(e));
        return;
      }
    }

    this.follow = true;
    this.chat.push('user', text);
    this.textInput.set('');
    this.awaiting.set(true);
    this.pendingSession = sessionId;
    this.pendingAgent = this.state.settings()?.agentEnabled === true;
    const req = { sessionId, message: text, model: this.state.model() };
    try {
      await (this.pendingAgent ? this.tauri.chatAgent(req) : this.tauri.chatStream(req));
    } catch (e) {
      this.chat.onFail(String(e));
      this.finishReply();
    }
  }

  /** The user scrolled: follow new content only while they stay at the bottom. */
  onFeedScroll(): void {
    const el = this.feed()?.nativeElement;
    if (el) this.follow = isAtBottom(el);
  }

  /** "Zatrzymaj" / Esc: asks the backend to stop the running reply. */
  async stop(): Promise<void> {
    const sessionId = this.pendingSession;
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

  /** Assistant turns that only carried tool calls have nothing to show. */
  isVisible(m: Message): boolean {
    return m.role !== 'assistant' || !!m.content || !!m.reasoning;
  }

  toolStatus(status: string): ToolCallStatus {
    return status === 'running' || status === 'error' || status === 'pending' ? status : 'done';
  }

  /** Answer from a "Czeka na zgodę" card. */
  decideTool(callId: string, decision: ToolDecision): void {
    const sessionId = this.pendingSession;
    if (!sessionId) return;
    this.tauri.resolveToolCall(sessionId, callId, decision).catch(e => this.chat.onFail(String(e)));
  }

  openSettings(): void {
    void this.router?.navigate(['/settings']);
  }

  recheckConnection(): void {
    void this.connection.check();
  }

  private finishReply(): void {
    this.awaiting.set(false);
    this.stopping.set(false);
    this.pendingSession = null;
    this.pendingAgent = false;
  }

  /** Event belongs to the reply in flight (and to the session on screen). */
  private isPending(sessionId: string): boolean {
    return sessionId === this.pendingSession;
  }

  private isShown(sessionId: string): boolean {
    return this.isPending(sessionId) && sessionId === this.state.sessionId();
  }

  private async listen(): Promise<void> {
    const [onChunk, onReasoning, onTool, onNotice, onDone, onError] = [
      this.tauri.onChunk(p => {
        if (this.isShown(p.sessionId)) this.chat.onDelta(p.delta);
      }),
      this.tauri.onReasoning(p => {
        if (this.isShown(p.sessionId)) this.chat.onReasoning(p.delta);
      }),
      this.tauri.onAgentTool(p => {
        if (this.isShown(p.sessionId)) this.chat.onAgentTool(p);
      }),
      this.tauri.onAgentNotice(p => {
        if (this.isShown(p.sessionId)) this.chat.onAgentNotice(p.message);
      }),
      this.tauri.onDone(p => {
        if (!this.isPending(p.sessionId)) return;
        const shown = this.isShown(p.sessionId);
        const agent = this.pendingAgent;
        this.finishReply();
        if (!shown) return;
        if (agent) {
          // The stored transcript (tool calls, results, answer) is the source of truth.
          void this.load(p.sessionId);
        } else {
          this.chat.onDone(p.fullText, p.cancelled, p.reasoning, p.reasoningMs, this.state.model() || null);
        }
      }),
      this.tauri.onError(p => {
        if (!this.isPending(p.sessionId)) return;
        if (this.isShown(p.sessionId)) this.chat.onFail(p.message);
        this.finishReply();
      }),
    ];
    const fns = await Promise.all([onChunk, onReasoning, onTool, onNotice, onDone, onError]);
    this.unlistens.push(...fns);
    this.destroyRef.onDestroy(() => {
      this.unlistens.forEach(u => u());
    });
  }

  /**
   * Markdown as HTML for `[innerHTML]`. `MarkdownService` already sanitizes it with DOMPurify
   * (allow-list); Angular's own sanitizer would also strip the code panel's copy button.
   */
  render(markdownText: string): SafeHtml {
    return this.sanitizer.bypassSecurityTrustHtml(this.markdown.render(markdownText));
  }

  /** „Kopiuj” under a reply: the whole answer as written by the model (Markdown). */
  copyMessage(m: Message): void {
    void copyText(m.content);
    this.copiedId.set(m.id);
    window.setTimeout(() => {
      if (this.copiedId() === m.id) this.copiedId.set(null);
    }, 1500);
  }

  /** Label of the reply being written: the selected model. */
  liveLabel(): string {
    return this.state.model() || 'Asystent';
  }

  /** Polish role names for the bubble label; assistant replies carry the model name. */
  roleLabel(m: Message): string {
    if (m.role === 'tool') {
      return m.toolName ?? 'narzędzie';
    }
    switch (m.role) {
      case 'user':
        return 'Użytkownik';
      case 'assistant':
        return m.model || 'Asystent';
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
    void copyText(text);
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