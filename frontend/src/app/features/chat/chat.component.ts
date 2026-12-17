import {
  afterEveryRender,
  Component,
  computed,
  DestroyRef,
  effect,
  ElementRef,
  inject,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { DomSanitizer, SafeHtml } from '@angular/platform-browser';
import { copyText } from '../../core/clipboard';
import { readDraft, writeDraft } from '../../core/drafts';
import { RequestInspectorComponent } from '../../shared/ui/request-inspector/request-inspector.component';
import { KitMenuComponent } from '../../shared/ui/kit-menu/kit-menu.component';
import { ProcessesMenuComponent } from '../../shared/ui/processes-menu/processes-menu.component';
import { PlanPanelComponent } from '../../shared/ui/plan-panel/plan-panel.component';
import { PLAN_TOOL, currentPlan } from './plan';
import { CommonModule } from '@angular/common';
import { TauriService } from '../../core/tauri.service';
import { MarkdownService } from '../../core/markdown.service';
import { AppState, PANE_FOCUSED, folderName } from '../../core/app-state';
import { ChatModel, ToolMark } from './chat.model';
import { AttachmentsModel, PendingAttachment, charsLabel, sizeLabel } from './attachments.model';
import { contextUsed, shortTokens, statsLabel } from './stats';
import { waitingLabel } from './waiting';
import { AttachmentChipComponent } from '../../shared/ui/attachment-chip/attachment-chip.component';
import { ImageViewerComponent } from '../../shared/ui/image-viewer/image-viewer.component';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { effortLabel, effortLevels } from './effort';
import { assistantLine } from './assistant';
import {
  activeToken,
  applySuggestion,
  kitPrompts,
  matchPrompts,
  SuggestToken,
  withBuiltins,
} from './suggest';
import { ConnectionModel } from '../../core/connection.model';
import { ConnectionWarningComponent } from '../../shared/ui/connection-warning/connection-warning.component';
import { ErrorBannerComponent } from '../../shared/ui/error-banner/error-banner.component';
import { ReasoningBlockComponent } from '../../shared/ui/reasoning-block/reasoning-block.component';
import {
  ToolCallCardComponent,
  ToolCallStatus,
} from '../../shared/ui/tool-call-card/tool-call-card.component';
import { UnlistenFn } from '@tauri-apps/api/event';
import type {
  AppSettings,
  AttachmentInfo,
  ChatRequest,
  SettingsPatch,
  FileChange,
  Message,
  SessionSummary,
  RequestEntry,
  KitItem,
  ProcessInfo,
  ToolDecision,
  VersionInfo,
} from '../../core/types';
import { FileChangesComponent } from '../../shared/ui/file-changes/file-changes.component';
import { sourcesByAnswer } from './sources';
import { frameDelay, LiveBlocks } from './live-blocks';
import { hideToolCallText } from './live-text';
import { MessageQueue } from './queue.model';
import { FindBarComponent } from './find-bar.component';
import {
  CompareColumn,
  CompareDialogComponent,
} from '../../shared/ui/compare-dialog/compare-dialog.component';
import { ArtifactPanelComponent } from '../../shared/ui/artifact-panel/artifact-panel.component';
import { ArtifactKind, artifactKind, previewDocument } from './artifact';
import { renderMermaid } from './mermaid';

/**
 * Chat view (per selected session): history from backend, streaming reply
 * from Tauri events, markdown bubbles + composer.
 */
/** Title of a session started by its first message (sidebar-sized). */
export function sessionTitle(text: string): string {
  const oneLine = text.replace(/\s+/g, ' ').trim();
  return oneLine.length <= 40 ? oneLine : oneLine.slice(0, 40).trimEnd() + '…';
}

/** Streamed fragments are shown at most this often (~30 fps): fewer re-renders at 100+ tok/s. */
/** The open "@" / "/" list: what it replaces, the options and the text shown when there are none. */
interface Suggestions {
  token: SuggestToken;
  items: { label: string; detail: string; value: string }[];
  empty: string;
}

/** Rendered messages kept (a long session plus edits). */
const RENDER_CACHE_SIZE = 500;
/** Callbacks of `app-file-changes` for one reply. */
interface Reverters {
  hunk: (path: string, header: string) => Promise<FileChange>;
  file: (path: string) => Promise<FileChange>;
}

/** Pause in typing before the draft's tokens are counted by the server. */
const DRAFT_COUNT_DELAY_MS = 400;
/** The composer's text is written down this long after the last key. */
const DRAFT_SAVE_MS = 400;

/** How long a message opened from the search stays marked. */
const FOUND_MS = 3000;

/** How close to the end (px) still counts as "at the bottom" for auto-scrolling. */
const FOLLOW_SLACK_PX = 48;

/** The feed is scrolled to (about) its end, so new content should keep it there. */
export function isAtBottom(el: {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
}): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight <= FOLLOW_SLACK_PX;
}

/** Agent tools that change the session's background processes. */
const PROCESS_TOOLS = ['start_process', 'stop_process'];

import {
  SubtaskCardComponent,
  SubtaskStatus,
} from '../../shared/ui/subtask-card/subtask-card.component';
import {
  SUBTASK_TOOL,
  isWorking,
  stoppedResult,
  subtaskArgs,
  subtaskChild,
  subtaskStatusLabel,
} from './subtask';
import { MessageEditorComponent } from './message-editor.component';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { currentLanguage, fmt, t } from '../../core/i18n/i18n';
/** One reply in flight in a pane (see `ChatComponent.runs`). */
interface ReplyRun {
  /** Agent run: its stored transcript is reloaded when it ends. */
  agent: boolean;
  /** Stop requested, waiting for `chat/done`. */
  stopping: boolean;
  /** Ctrl+Enter in plain chat stopped it: its queue goes out right after it. */
  sendAfterStop: boolean;
}

@Component({
  imports: [
    TranslatePipe,
    ArtifactPanelComponent,
    CompareDialogComponent,
    AttachmentChipComponent,
    ConfirmDialogComponent,
    ImageViewerComponent,
    CommonModule,
    ConnectionWarningComponent,
    ErrorBannerComponent,
    FileChangesComponent,
    FindBarComponent,
    ReasoningBlockComponent,
    RequestInspectorComponent,
    KitMenuComponent,
    MessageEditorComponent,
    ProcessesMenuComponent,
    PlanPanelComponent,
    ToolCallCardComponent,
    SubtaskCardComponent,
  ],
  selector: 'app-chat',
  templateUrl: './chat.component.html',
  styleUrl: './chat.component.scss',
  host: { '(document:keydown.escape)': 'onEscape()' },
})
export class ChatComponent {
  readonly chat = new ChatModel();
  /** Files picked for the next message. */
  readonly files = new AttachmentsModel((input) => this.tauri.inspectAttachment(input));
  /** Image thumbnails by attachment id (history: loaded from the backend; echo: local preview). */
  readonly thumbs = signal<ReadonlyMap<number, string>>(new Map());
  private readonly thumbsAsked = new Set<number>();
  /** The picture of a sent message shown enlarged. */
  readonly zoomed = signal<{ src: string; name: string } | null>(null);
  readonly statsLabel = statsLabel;
  /** Context window of the active model (null = unknown). */
  readonly contextLimit = signal<number | null>(null);
  /** Tokens the conversation takes (from the latest reply's usage). */
  readonly contextUsed = computed(() => contextUsed(this.chat.messages()));
  readonly contextPercent = computed(() => {
    const used = this.contextUsed();
    const limit = this.contextLimit();
    return used != null && limit ? Math.min(100, Math.round((used / limit) * 100)) : null;
  });
  /** Meter text: short numbers ("10,7k + 6 / 262k"); the exact ones go to `ctxExact`. */
  readonly ctxShort = computed(() => {
    const draft = this.draftTokens();
    const limit = this.contextLimit();
    return (
      shortTokens(this.contextUsed() ?? 0) +
      (draft ? ` + ${draft}` : '') +
      (limit ? ` / ${shortTokens(limit)}` : '')
    );
  });
  /** "Kompaktuj" makes sense once there is an exchange and no reply runs. */
  readonly canCompact = computed(() => this.chat.messages().length >= 2 && !this.awaiting());
  /** "1240 z 32 768 tokenów (4%)" — aria-valuetext and the tooltip. */
  readonly ctxExact = computed(() => {
    const used = this.contextUsed() ?? 0;
    const draft = this.draftTokens();
    const limit = this.contextLimit();
    const base = limit
      ? t('chat.ctx-of', { used, limit: fmt(limit), percent: this.contextPercent() ?? 0 })
      : t('chat.ctx-no-limit', { used });
    return draft ? t('chat.ctx-draft', { base, draft }) : base;
  });
  /** Ids for attachments of the local echo (negative: never clash with stored ones). */
  private localAttachmentId = -1;
  readonly textInput = signal('');
  /**
   * Replies in flight in this pane, by session: several conversations may answer at once
   * (the backend runs each session on its own). The one on screen drives dots, Stop and the queue.
   */
  private readonly runs = signal<ReadonlyMap<string, ReplyRun>>(new Map());
  /** A reply runs in the conversation on screen. */
  readonly awaiting = computed(() => {
    const sid = this.state.sessionId();
    return !!sid && this.runs().has(sid);
  });
  /** Stop requested for the conversation on screen; waiting for its `chat/done` (cancelled). */
  readonly stopping = computed(() => {
    const sid = this.state.sessionId();
    return !!sid && !!this.runs().get(sid)?.stopping;
  });
  readonly connection = inject(ConnectionModel);
  private readonly sanitizer = inject(DomSanitizer);
  /** Message whose „Kopiuj” was just clicked (shows „Skopiowano” for a moment). */
  readonly copiedId = signal<number | null>(null);
  /** The conversation on screen while its reply is in flight (else null). */
  private get pendingSession(): string | null {
    const sid = this.state.sessionId();
    return sid && this.runs().has(sid) ? sid : null;
  }
  /** Text and reasoning streamed so far per running session, with where each tool call came in
   *  (`at`) — replayed in that order when the user comes back. */
  private readonly streamed = new Map<
    string,
    { text: string; reasoning: string; at: Map<string, ToolMark> }
  >();
  /** Ticks every second while a reply is awaited here (the seconds of `waitingText`). */
  private readonly clock = signal(Date.now());
  /** When the model got its current input (the request, or the result of the last tool). */
  private readonly waitSince = signal(Date.now());

  /** Status shown while the model has not written anything yet (mockup `Czat v17`). */
  readonly waitingText = computed(() => {
    const messages = this.chat.messages();
    let question: Message | undefined;
    for (let i = messages.length - 1; i >= 0 && !question; i--)
      if (messages[i].role === 'user') question = messages[i];
    return waitingLabel({
      attachments: question?.attachments ?? [],
      lastTool: this.chat.waitingTool(),
      seconds: Math.max(0, Math.floor((this.clock() - this.waitSince()) / 1000)),
      historyTokens: this.contextUsed(),
    });
  });

  /** The reply in flight belongs to the conversation on screen (typing dots, Stop, Esc, queue). */
  readonly busyHere = this.awaiting;
  /** The reply on screen comes from the agent (history is reloaded when it ends). */
  private get pendingAgent(): boolean {
    const sid = this.pendingSession;
    return !!sid && !!this.runs().get(sid)?.agent;
  }
  /** The reply on screen is the agent's (the template: files cannot be steered). */
  readonly agentReplyHere = computed(() => this.pendingAgent);
  /** Messages queued in the conversation on screen. */
  readonly queuedHere = computed(() => this.queued.of(this.state.sessionId()));

  private beginRun(sessionId: string, agent: boolean): void {
    this.streamed.set(sessionId, { text: '', reasoning: '', at: new Map() });
    this.state.setReplying(sessionId, true);
    this.runs.update((m) =>
      new Map(m).set(sessionId, { agent, stopping: false, sendAfterStop: false }),
    );
  }

  private patchRun(sessionId: string, change: Partial<ReplyRun>): void {
    const run = this.runs().get(sessionId);
    if (run) this.runs.update((m) => new Map(m).set(sessionId, { ...run, ...change }));
  }
  /** Session created by `send()`; its (empty) history must not be loaded over the echo. */
  private freshSession: string | null = null;

  /** Arguments of every stored tool call, by call id (for history tool cards). */
  /** Web pages behind each answer (shown under it, see `sources.ts`). */
  readonly sources = computed(() => sourcesByAnswer(this.chat.messages()));

  openSource(url: string): void {
    void this.tauri.openUrl(url).catch((e) => this.state.setError(String(e)));
  }

  readonly subtaskTool = SUBTASK_TOOL;

  /** What a `delegate_task` card shows: A's tool status joined with session B's progress. */
  subtask(callId: string, args: string, toolStatus: string, output: string | null) {
    const a = subtaskArgs(args);
    const all = this.state.subtasks();
    const progress = Object.values(all).find((p) => p.callId === callId);
    let status: SubtaskStatus;
    if (isWorking(progress)) status = progress!.status as SubtaskStatus;
    else if (toolStatus === 'running') status = 'running';
    else if (toolStatus === 'error')
      status = progress?.status === 'cancelled' || stoppedResult(output) ? 'cancelled' : 'error';
    else status = 'done';
    const label =
      status === 'running' && !isWorking(progress)
        ? t('subtask.starting')
        : subtaskStatusLabel(isWorking(progress) ? progress : ({ status } as never));
    const child = subtaskChild(callId, this.state.sessionList(), all);
    return {
      ...a,
      status,
      label,
      tool: progress?.tool ?? null,
      output: output ?? '',
      canOpen: child !== null,
    };
  }

  /** Session B of a subtask card, opened beside this chat. */
  openSubtask(callId: string): void {
    const id = subtaskChild(callId, this.state.sessionList(), this.state.subtasks());
    if (!id) return;
    const known = this.state.sessionList().find((s) => s.id === id);
    const title = this.state.subtasks()[id]?.title ?? t('subtask.default-title');
    this.state.openBeside(known ?? { id, title, createdAt: 0, updatedAt: 0, projectDir: null });
  }

  /** "Zatrzymaj" on a subtask card: stops only session B (A gets "przerwane" and goes on). */
  stopSubtask(callId: string): void {
    const id = subtaskChild(callId, this.state.sessionList(), this.state.subtasks());
    if (id) void this.tauri.cancelChat(id).catch((e) => this.chat.onFail(String(e)));
  }

  readonly toolArgs = computed(() => {
    const args = new Map<string, string>();
    for (const m of this.chat.messages()) {
      if (!m.toolCalls) continue;
      try {
        for (const c of JSON.parse(m.toolCalls) as {
          id?: string;
          function?: { arguments?: string };
        }[]) {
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
  private readonly composerInput = viewChild<ElementRef<HTMLTextAreaElement>>('composerInput');

  /** "@" file / "/" prompt list above the composer (null = closed). */
  readonly suggest = signal<Suggestions | null>(null);
  readonly suggestIndex = signal(0);
  /** Ignores file lists that arrive after the user typed on. */
  private suggestSeq = 0;
  /** Keep the newest content in view; off while the user reads earlier messages. */
  private follow = true;
  /** Height of the feed's content after the last render. */
  private feedHeight = 0;
  /** A search hit being shown: that message is marked for a moment (`.msg.found`). */
  readonly found = signal<number | null>(null);
  /** Artifact preview beside the chat (closed on session change). */
  readonly artifact = signal<{
    kind: ArtifactKind;
    code: string;
    url: string | null;
    error: string | null;
  } | null>(null);
  /** "Podgląd" button that opened the preview: focus goes back to it on close. */
  private artifactOpener: HTMLElement | null = null;
  /** Ignores a slow preview that finished after another was opened. */
  private artifactSeq = 0;
  /** Ctrl+F bar over the feed (closed on session change). */
  readonly findOpen = signal(false);
  readonly feedEl = computed(() => this.feed()?.nativeElement);
  private readonly findBar = viewChild(FindBarComponent);
  /** Message to scroll into view after the next render. */
  private scrollTarget: number | null = null;
  private foundTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private readonly tauri: TauriService,
    private readonly state: AppState,
    private readonly markdown: MarkdownService,
    private readonly destroyRef: DestroyRef,
  ) {
    void this.listen();
    afterEveryRender(() => {
      const el = this.feed()?.nativeElement;
      if (el && this.follow) {
        // Content that grew even a little (the buttons under a finished reply) is shown whole;
        // otherwise a small scroll up by the user stays.
        const grew = el.scrollHeight !== this.feedHeight;
        this.feedHeight = el.scrollHeight;
        const hidden = el.scrollHeight - el.scrollTop - el.clientHeight;
        if (grew ? hidden > 1 : !isAtBottom(el)) el.scrollTo({ top: el.scrollHeight });
      }
      if (el && this.scrollTarget !== null) {
        el.querySelector(`[data-msg-id="${this.scrollTarget}"]`)?.scrollIntoView({
          block: 'center',
        });
        this.scrollTarget = null;
      }
    });
    // A question from the quick-ask window: the focused pane (already reset to a new chat by
    // `askQuick`) sends it once its own session change has been applied.
    effect(() => {
      const quick = this.state.quickAsk();
      if (!quick || !this.paneFocused() || !this.hostEl.nativeElement.isConnected) return;
      untracked(() => this.state.quickAsk.set(null));
      setTimeout(() => {
        this.textInput.set(quick.text);
        void this.send();
      });
    });
    // The status line's seconds: from the request, again from each finished tool.
    effect(() => {
      this.chat.waitingTool();
      untracked(() => this.waitSince.set(Date.now()));
    });
    effect((onCleanup) => {
      if (!this.busyHere()) return;
      untracked(() => this.clock.set(Date.now()));
      const timer = setInterval(() => this.clock.set(Date.now()), 1000);
      onCleanup(() => clearInterval(timer));
    });
    // Ctrl+F (App shortcut): open the bar, or focus it again when it is open.
    effect(() => {
      if (this.state.findRequest() === 0) return;
      if (
        !this.hostEl.nativeElement.isConnected ||
        !untracked(this.state.sessionId) ||
        !untracked(this.paneFocused)
      )
        return;
      if (untracked(this.findOpen)) untracked(this.findBar)?.focus();
      else this.findOpen.set(true);
    });
    effect(() => {
      this.state.sessionId();
      this.findOpen.set(false);
      this.artifact.set(null);
    });
    // A search hit from the sidebar: once its message is loaded, show it instead of the end.
    effect(() => {
      const focus = this.state.focusMessage();
      if (!focus || focus.sessionId !== this.state.sessionId()) return;
      if (!this.chat.messages().some((m) => m.id === focus.messageId)) return;
      this.state.focusMessage.set(null);
      this.follow = false;
      this.scrollTarget = focus.messageId;
      this.found.set(focus.messageId);
      clearTimeout(this.foundTimer);
      this.foundTimer = setTimeout(() => this.found.set(null), FOUND_MS);
    });
    effect(() => {
      const key = this.state.sessionId() ?? '';
      untracked(() => this.swapDraft(key));
    });
    effect(() => {
      this.textInput();
      clearTimeout(this.draftTimer);
      this.draftTimer = setTimeout(() => this.saveDraft(), DRAFT_SAVE_MS);
    });
    // Closing or reloading the window must not lose the last words.
    const leave = () => this.saveDraft();
    window.addEventListener('pagehide', leave);
    this.destroyRef.onDestroy(() => {
      window.removeEventListener('pagehide', leave);
      this.saveDraft();
    });
    effect(() => {
      const sid = this.state.sessionId();
      if (sid && sid === this.freshSession) {
        // Just created for the message being sent: nothing to load, keep the echo.
        this.freshSession = null;
      } else if (sid) {
        this.follow = true;
        this.compactNote.set(null);
        this.changesOpen.set(new Set());
        void this.load(sid);
      } else {
        this.chat.reset();
      }
      if (sid) {
        void this.refreshProcesses(sid);
      } else {
        this.processes.set([]);
      }
    });
    effect(() => {
      this.state.project();
      untracked(() => {
        this.kit.set([]);
        void this.refreshKit();
      });
    });
    // A subtask session still working: this pane follows its run live (stream, tools, approvals, Stop).
    effect(() => {
      const sid = this.state.sessionId();
      if (!sid || !isWorking(this.state.subtasks()[sid]) || untracked(this.runs).has(sid)) return;
      untracked(() => {
        this.follow = true;
        this.beginRun(sid, true); // the stored transcript is reloaded when it ends
      });
    });
    // Context window: re-read when the model or the settings change.
    effect(() => {
      const model = this.state.model();
      this.state.settings();
      if (!model) {
        this.contextLimit.set(null);
        return;
      }
      this.tauri
        .modelContext(model)
        .then((n) => this.contextLimit.set(n))
        .catch(() => this.contextLimit.set(null));
    });
    effect(() => {
      for (const m of this.chat.messages()) {
        for (const a of m.attachments ?? []) {
          if (a.kind === 'image' && a.id > 0 && !this.thumbsAsked.has(a.id))
            void this.loadThumb(a.id);
        }
      }
    });
  }

  private async loadThumb(id: number): Promise<void> {
    this.thumbsAsked.add(id);
    try {
      const url = await this.tauri.attachmentImage(id);
      if (url) this.thumbs.update((m) => new Map(m).set(id, url));
    } catch {
      // no thumbnail — the chip shows a file icon
    }
  }

  /** Paperclip / drop / paste. */
  attach(list: FileList | null | undefined): void {
    if (list?.length) void this.files.add(Array.from(list));
  }

  onPick(event: Event): void {
    const el = event.target as HTMLInputElement;
    this.attach(el.files);
    el.value = ''; // the same file can be picked again
  }

  onDragOver(event: DragEvent): void {
    if (event.dataTransfer?.types.includes('Files')) event.preventDefault();
  }

  onDrop(event: DragEvent): void {
    if (!event.dataTransfer?.files.length) return;
    event.preventDefault();
    this.attach(event.dataTransfer.files);
  }

  onPaste(event: ClipboardEvent): void {
    const files = event.clipboardData?.files;
    if (!files?.length) return; // plain text paste stays as usual
    event.preventDefault();
    this.attach(files);
  }

  pendingDetail(a: PendingAttachment): string {
    // A scanned PDF goes through OCR (about a second per page).
    if (a.status === 'checking')
      return t(/\.pdf$/i.test(a.name) ? 'chat.attachment-reading-pdf' : 'app.conn-checking');
    if (a.status === 'error') return a.error ?? t('inspector.error');
    return this.attachmentDetail(
      a.check?.kind ?? 'text',
      a.size,
      a.check?.chars ?? 0,
      a.check?.truncated ?? false,
    );
  }

  storedDetail(a: AttachmentInfo): string {
    return this.attachmentDetail(a.kind, a.size, a.chars, a.truncated);
  }

  private attachmentDetail(kind: string, size: number, chars: number, truncated: boolean): string {
    if (kind === 'image') return `${t('chat.attachment-image')} · ${sizeLabel(size)}`;
    return `${charsLabel(chars)}${truncated ? t('chat.attachment-truncated') : ''} · ${sizeLabel(size)}`;
  }

  /** Without a session the first message creates one, so only text is required. */
  /** Messages typed while the model answers (Enter) or handed to the running agent (Ctrl+Enter). */
  readonly queued = new MessageQueue();

  canSend(): boolean {
    const hasContent = this.textInput().trim().length > 0 || this.files.items().length > 0;
    return hasContent && this.files.ready() && !this.awaiting();
  }

  async load(sessionId: string): Promise<void> {
    try {
      const messages = await this.tauri.getMessages(sessionId);
      // Another conversation was opened meanwhile: this history is not for the screen.
      if (this.state.sessionId() !== sessionId) return;
      this.chat.setHistory(messages);
      // An agent reply still running here: its cards so far existed only as events, which
      // this pane missed while it showed another session (a pending approval among them).
      // A reply still running here (the user comes back to it): what it wrote meanwhile.
      const cards =
        this.pendingAgent && this.pendingSession === sessionId
          ? await this.tauri.liveToolCalls(sessionId).catch(() => [])
          : [];
      if (this.isShown(sessionId)) {
        const buf = this.streamed.get(sessionId) ?? { text: '', reasoning: '', at: new Map() };
        this.chat.replay(buf, buf.at, cards);
      }
    } catch (e) {
      this.chat.onFail(String(e));
    }
    await Promise.all([this.refreshVersions(sessionId), this.refreshSummary(sessionId)]);
  }

  /** Summary of a compacted session: the divider sits before the first message after it. */
  readonly summary = signal<SessionSummary | null>(null);
  readonly summaryOpen = signal(false);
  readonly summaryBeforeId = computed(() => {
    const s = this.summary();
    return s ? (this.chat.messages().find((m) => m.id > s.upto)?.id ?? null) : null;
  });
  readonly compacting = signal(false);
  readonly compactNote = signal<string | null>(null);

  private async refreshSummary(sessionId: string): Promise<void> {
    let s: SessionSummary | null = null;
    try {
      s = await this.tauri.sessionSummary(sessionId);
    } catch {
      // no summary shown
    }
    if (this.state.sessionId() !== sessionId) return;
    if (s?.createdAt !== this.summary()?.createdAt) this.summaryOpen.set(false);
    this.summary.set(s ?? null);
  }

  /** "Kompaktuj": summarizes the older part of the conversation now. */
  async compact(): Promise<void> {
    const sessionId = this.state.sessionId();
    const model = this.state.model();
    if (!sessionId || !model || this.awaiting() || this.compacting()) return;
    this.compacting.set(true);
    this.compactNote.set(null);
    try {
      const s = await this.tauri.compactSession(sessionId, model);
      if (s) {
        this.summary.set(s);
        this.summaryOpen.set(false);
      } else {
        this.compactNote.set(t('chat.compact-too-short'));
      }
    } catch (e) {
      this.compactNote.set(t('chat.compact-failed', { error: String(e) }));
    } finally {
      this.compacting.set(false);
    }
  }

  /** Replies whose file changes are shown ("Pokaż zmiany") and what was read for them. */
  readonly changesOpen = signal<ReadonlySet<number>>(new Set());
  readonly fileChanges = signal<ReadonlyMap<number, FileChange[]>>(new Map());

  async toggleChanges(m: Message): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!m.checkpoint || !sessionId) return;
    if (this.changesOpen().has(m.id)) {
      this.changesOpen.update((s) => new Set([...s].filter((id) => id !== m.id)));
      return;
    }
    try {
      // Read again on every open: the files may have changed since.
      const list = await this.tauri.checkpointChanges(sessionId, m.checkpoint.id);
      this.fileChanges.update((x) => new Map(x).set(m.id, list));
      this.changesOpen.update((s) => new Set(s).add(m.id));
    } catch (e) {
      this.chat.onFail(String(e));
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
            this.fileChanges.update((x) => new Map(x).set(m.id, list));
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

  /** Exact tokens of the message being typed (null = unknown / server cannot count). */
  readonly draftTokens = signal<number | null>(null);
  private countTimer: ReturnType<typeof setTimeout> | null = null;

  /** Asks the server for the draft's token count after typing pauses. */
  private countDraft(text: string): void {
    if (this.countTimer) clearTimeout(this.countTimer);
    if (!text.trim()) {
      this.draftTokens.set(null);
      return;
    }
    this.countTimer = setTimeout(async () => {
      try {
        const n = await this.tauri.countTokens(text);
        if (this.textInput() === text) this.draftTokens.set(n);
      } catch {
        this.draftTokens.set(null);
      }
    }, DRAFT_COUNT_DELAY_MS);
  }

  /** "‹ 2/3 ›" under the last reply (null = only one version). */
  readonly versions = signal<VersionInfo | null>(null);

  private async refreshVersions(sessionId: string): Promise<void> {
    try {
      const v = await this.tauri.replyVersions(sessionId);
      if (sessionId === this.state.sessionId()) this.versions.set(v);
    } catch {
      this.versions.set(null);
    }
  }

  async showVersion(index: number): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId || this.awaiting()) return;
    try {
      const model = await this.tauri.switchReplyVersion(sessionId, index);
      // The conversation goes on with the model that wrote the shown version.
      if (model && sessionId === this.state.sessionId()) this.state.setModel(model);
      await this.load(sessionId);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  async send(): Promise<void> {
    const text = this.textInput().trim();
    if (!this.canSend()) return;
    const pending = this.files.items();
    let sessionId = this.state.sessionId();
    if (!sessionId) {
      try {
        let session = await this.tauri.createSession(
          sessionTitle(text || pending.map((a) => a.name).join(', ')),
        );
        // The first message of a new chat already works in the chosen project.
        const project = this.state.project();
        if (project) {
          await this.tauri.setSessionProject(session.id, project);
          session = { ...session, projectDir: project };
        }
        const agent = this.state.sessionAgent();
        if (agent !== null) {
          await this.tauri.setSessionAgent(session.id, agent);
          session = { ...session, agent };
        }
        if (this.state.sessionReadOnly()) {
          await this.tauri.setSessionReadOnly(session.id, true);
          session = { ...session, readOnly: true };
        }
        if (this.state.sessionAutonomous()) {
          await this.tauri.setSessionAutonomous(session.id, true);
          session = { ...session, autonomous: true };
        }
        const assistant = this.state.sessionAssistant();
        if (assistant) session = await this.tauri.setSessionAssistant(session.id, assistant);
        this.freshSession = session.id;
        this.state.addSession(session);
        this.carryDraft = true; // the draft being sent belongs to the new session
        this.state.setSessionId(session.id);
        sessionId = session.id;
      } catch (e) {
        this.chat.onFail(String(e));
        return;
      }
    }

    this.follow = true;
    const attachments = this.files.inputs();
    this.chat.push('user', text, this.echoOf(pending));
    this.files.clear();
    this.textInput.set('');
    this.countDraft('');
    // The backend stores the model with the session; the sidebar row shows it.
    if (this.state.model()) this.state.patchSession(sessionId, { model: this.state.model() });
    await this.startReply({
      sessionId,
      message: text,
      model: this.state.model(),
      ...(attachments.length ? { attachments } : {}),
    });
  }

  /** The sent message's files as history chips (local ids; image thumbnails kept). */
  private echoOf(pending: PendingAttachment[]): AttachmentInfo[] {
    return pending.map((a) => {
      const id = this.localAttachmentId--;
      if (a.preview) this.thumbs.update((m) => new Map(m).set(id, a.preview!));
      return {
        id,
        name: a.name,
        mime: a.input.mime,
        kind: a.check?.kind ?? 'text',
        size: a.size,
        chars: a.check?.chars ?? 0,
        truncated: a.check?.truncated ?? false,
      };
    });
  }

  /** Message being edited in place (its id in the list). */
  readonly editingId = signal<number | null>(null);
  readonly editText = signal('');

  /** The last assistant message on screen ("Ponów" is offered only there). */
  readonly lastReplyId = computed(() => {
    const ms = this.chat.messages();
    for (let i = ms.length - 1; i >= 0; i--) {
      if (ms[i].role === 'user') return null;
      if (ms[i].role === 'assistant' && this.isVisible(ms[i])) return ms[i].id;
    }
    return null;
  });

  startEdit(m: Message): void {
    this.editingId.set(m.id);
    this.editText.set(m.content);
  }

  cancelEdit(): void {
    this.editingId.set(null);
  }

  /** "Porównaj" menu under the last reply; models other than the conversation's. */
  readonly compareMenu = signal(false);
  readonly compareModels = signal<string[]>([]);
  /** The menu opens downward when its button is in the upper part of the window (room above is short). */
  readonly compareBelow = signal(false);
  /** "Porównanie odpowiedzi" dialog (null = closed). */
  readonly compare = signal<{ question: string; columns: CompareColumn[] } | null>(null);

  async toggleCompareMenu(): Promise<void> {
    const open = !this.compareMenu();
    this.compareMenu.set(open);
    if (!open) return;
    const btn = this.hostEl.nativeElement.querySelector<HTMLElement>('.compare-btn');
    this.compareBelow.set((btn?.getBoundingClientRect().top ?? Infinity) < window.innerHeight / 2);
    const current = this.state.model();
    const recent = this.state.settings()?.recentModels ?? [];
    const pick = (list: string[]) =>
      [...new Set(list)].filter((m) => m && m !== current).sort((a, b) => a.localeCompare(b));
    this.compareModels.set(pick(recent));
    const server = await this.tauri.refreshModels().catch(() => [] as string[]);
    this.compareModels.set(pick([...server, ...recent]));
    setTimeout(() =>
      this.hostEl.nativeElement.querySelector<HTMLElement>('.compare-menu button')?.focus(),
    );
  }

  /** A new version of the last reply written by `model`; the conversation keeps its model. */
  async compareWith(model: string): Promise<void> {
    this.compareMenu.set(false);
    const users = this.chat.messages().filter((m) => m.role === 'user');
    if (users.length) await this.resend(users.length - 1, null, model);
  }

  async openCompare(): Promise<void> {
    this.compareMenu.set(false);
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
      this.compare.set({
        question,
        columns: list.map((version) => ({ version, html: this.render(version.content) })),
      });
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  async pickCompared(index: number): Promise<void> {
    this.compare.set(null);
    await this.showVersion(index);
  }

  /** Session whose last reply ended with an error: its banner offers „Ponów”. */
  readonly failedReply = signal<string | null>(null);

  /** "Ponów": answer the last user message again. */
  async regenerate(): Promise<void> {
    const users = this.chat.messages().filter((m) => m.role === 'user');
    if (users.length) await this.resend(users.length - 1, null);
  }

  /** "Wyślij ponownie" after editing a user message. */
  async saveEdit(m: Message): Promise<void> {
    const text = this.editText().trim();
    if (!text) return;
    const ordinal = this.chat
      .messages()
      .filter((x) => x.role === 'user')
      .indexOf(m);
    this.editingId.set(null);
    if (ordinal >= 0) await this.resend(ordinal, text);
  }

  /**
   * Rewinds the session to its `ordinal`-th user message (ids on screen may be local
   * echoes, so the stored list decides) and asks for a new answer.
   */
  private async resend(ordinal: number, text: string | null, compareModel?: string): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId || this.awaiting()) return;
    try {
      const stored = await this.tauri.getMessages(sessionId);
      const target = stored.filter((m) => m.role === 'user')[ordinal];
      if (!target) return;
      await this.tauri.rewindSession(sessionId, target.id, text);
      const kept = stored.slice(0, stored.indexOf(target) + 1);
      if (text != null) kept[kept.length - 1] = { ...target, content: text };
      this.chat.setHistory(kept);
      await this.startReply({
        sessionId,
        message: text ?? target.content,
        model: compareModel ?? this.state.model(),
        regenerate: true,
        ...(compareModel ? { compare: true } : {}),
      });
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  readonly folderName = folderName;

  /** Project chip: choose the folder this chat works in. */
  async chooseProject(): Promise<void> {
    try {
      const dir = await this.tauri.pickFolder();
      if (dir) await this.applyProject(dir);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  async clearProject(): Promise<void> {
    try {
      await this.applyProject(null);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  private async applyProject(dir: string | null): Promise<void> {
    const sessionId = this.state.sessionId();
    if (sessionId) {
      await this.tauri.setSessionProject(sessionId, dir);
      this.state.projectChanged.set({ sessionId, dir });
    }
    this.state.project.set(dir);
  }

  /** Files of the project's `.agents` folder (rules, skills, commands, roles) with their switches. */
  readonly kit = signal<KitItem[]>([]);

  /** Read again when shown: the files are edited outside the app. */
  async refreshKit(): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    const list = await this.tauri.projectKit(dir).catch(() => null);
    if (list && dir === this.state.project()) this.kit.set(list);
  }

  async toggleKit(item: KitItem): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    try {
      const list = await this.tauri.setProjectKit(dir, item.path, !item.enabled);
      if (dir === this.state.project()) this.kit.set(list);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  async openKitFolder(): Promise<void> {
    const dir = this.state.project();
    if (!dir) return;
    try {
      await this.tauri.openProjectKit(dir);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  /** Reply whose file changes wait for confirmation in the dialog. */
  readonly pendingRestore = signal<Message | null>(null);

  restoreMessage(m: Message): string {
    const files = m.checkpoint?.files ?? [];
    return t('chat.restore-message', { files: files.join(', ') });
  }

  async confirmRestore(): Promise<void> {
    const m = this.pendingRestore();
    const sessionId = this.state.sessionId();
    this.pendingRestore.set(null);
    if (!m?.checkpoint || !sessionId) return;
    try {
      await this.tauri.restoreCheckpoint(sessionId, m.checkpoint.id);
      await this.load(sessionId);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  /** "Kontynuuj": the rest of a reply cut off by max_tokens, appended to the same message. */
  async continueReply(): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId || this.awaiting()) return;
    try {
      // Ids on screen may be local echoes: the stored list has the real one.
      const last = (await this.tauri.getMessages(sessionId)).at(-1);
      if (!last || last.role !== 'assistant') return;
      this.follow = true;
      this.beginRun(sessionId, true); // the stored message is the source of truth: reload on done
      await this.tauri.continueReply(sessionId, last.id, this.state.model());
    } catch (e) {
      this.chat.onFail(String(e));
      this.finishReply(sessionId);
    }
  }

  /** The "Internet" chip: the model may search the web; saved right away. */
  readonly webSearch = computed(() => this.state.settings()?.webSearch === true);
  /** Agent mode of this chat: its own choice (chip "Agent"), else the default from the settings. */
  readonly agentOn = computed(
    () => this.state.sessionAgent() ?? this.state.settings()?.agentEnabled === true,
  );

  async toggleAgent(): Promise<void> {
    const on = !this.agentOn();
    this.state.sessionAgent.set(on);
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionAgent(sessionId, on);
      this.state.patchSession(sessionId, { agent: on });
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  /** Saved assistants (Ustawienia → Asystenci); the chip shows only when there is one. */
  readonly assistants = computed(() => this.state.settings()?.assistants ?? []);
  readonly assistantName = computed(
    () => this.assistants().find((a) => a.id === this.state.sessionAssistant())?.name ?? null,
  );
  /** "Asystent" menu open. */
  readonly assistantMenu = signal(false);
  /** Id of the chat's assistant (null = none). */
  readonly assistantId = computed(() => this.state.sessionAssistant());
  readonly assistantLine = assistantLine;

  toggleAssistantMenu(): void {
    const open = !this.assistantMenu();
    this.assistantMenu.set(open);
    if (open)
      setTimeout(() =>
        document.querySelector<HTMLElement>('.assistant-menu [aria-checked=true]')?.focus(),
      );
  }

  /** Picks the chat's assistant: its model and agent mode apply at once (a new chat stores it later). */
  async pickAssistant(id: string | null): Promise<void> {
    this.assistantMenu.set(false);
    this.focusChip('.assistant-chip');
    const sessionId = this.state.sessionId();
    if (!sessionId) {
      this.state.sessionAssistant.set(id);
      const a = this.assistants().find((x) => x.id === id);
      if (a?.model) this.state.setModel(a.model);
      if (a?.agent !== undefined && a.agent !== null) this.state.sessionAgent.set(a.agent);
      return;
    }
    try {
      const s = await this.tauri.setSessionAssistant(sessionId, id);
      this.state.sessionAssistant.set(s.assistant ?? null);
      if (s.model) this.state.setModel(s.model);
      this.state.sessionAgent.set(s.agent ?? null);
      this.state.patchSession(sessionId, {
        assistant: s.assistant,
        model: s.model,
        agent: s.agent,
      });
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  manageAssistants(): void {
    this.assistantMenu.set(false);
    this.state.openSettings('assistants');
  }

  /** Read-only mode of this chat (chip "Tylko odczyt", shown with agent mode on). */
  readonly readOnly = computed(() => this.state.sessionReadOnly());

  /** Autonomous mode of this chat (risky): every tool call runs without asking. */
  readonly autonomous = computed(() => this.state.sessionAutonomous());
  /** The confirmation shown before autonomous mode is turned on. */
  readonly confirmAutonomous = signal(false);

  toggleAutonomous(): void {
    if (!this.agentOn()) return; // greyed out: there are no tools to approve
    if (this.autonomous()) void this.setAutonomous(false);
    else this.confirmAutonomous.set(true);
  }

  async setAutonomous(on: boolean): Promise<void> {
    this.confirmAutonomous.set(false);
    this.state.sessionAutonomous.set(on);
    if (on) this.state.sessionReadOnly.set(false); // the backend does the same
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionAutonomous(sessionId, on);
      this.state.patchSession(
        sessionId,
        on ? { autonomous: true, readOnly: false } : { autonomous: false },
      );
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  async toggleReadOnly(): Promise<void> {
    if (!this.agentOn()) return; // greyed out: nothing to restrict without the agent
    const on = !this.readOnly();
    this.state.sessionReadOnly.set(on);
    if (on) this.state.sessionAutonomous.set(false); // the backend does the same
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionReadOnly(sessionId, on);
      this.state.patchSession(sessionId, { readOnly: on });
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  /** "Rozgałęź": the conversation up to this reply continues in a new session. */
  async fork(m: Message): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId || this.awaiting()) return;
    try {
      const s = await this.tauri.forkSession(sessionId, m.id);
      this.state.addSession(s);
      this.state.project.set(s.projectDir ?? null);
      if (s.model) this.state.setModel(s.model);
      this.state.sessionAgent.set(s.agent ?? null);
      this.state.sessionAssistant.set(s.assistant ?? null);
      this.state.sessionReadOnly.set(s.readOnly ?? false);
      this.state.sessionAutonomous.set(s.autonomous ?? false);
      this.state.setSessionId(s.id);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  /** Reasoning level sent with the next messages ("" = server default). */
  readonly effort = computed(() => this.state.settings()?.reasoningEffort ?? '');
  /** Levels of the current model (its own list from the settings, else the defaults). */
  readonly efforts = computed(() =>
    effortLevels(this.state.settings()?.modelEfforts ?? [], this.state.model()).map((value) => ({
      value,
      label: effortLabel(value),
    })),
  );
  /** The stored level, or auto when the current model does not offer it (then nothing is sent). */
  readonly effortShown = computed(() =>
    this.efforts().some((e) => e.value === this.effort()) ? this.effort() : '',
  );

  /** "Myślenie" menu open. */
  readonly effortMenu = signal(false);
  /** auto + the model's levels. */
  readonly effortOptions = computed(() => [{ value: '', label: 'auto' }, ...this.efforts()]);
  readonly effortName = computed(
    () => this.effortOptions().find((e) => e.value === this.effortShown())?.label ?? 'auto',
  );

  toggleEffortMenu(): void {
    const open = !this.effortMenu();
    this.effortMenu.set(open);
    // focus the chosen level once the menu has rendered
    if (open)
      setTimeout(() =>
        document.querySelector<HTMLElement>('.effort-menu [aria-checked=true]')?.focus(),
      );
  }

  async pickEffort(value: string): Promise<void> {
    this.effortMenu.set(false);
    this.focusChip('.effort-chip:not(.assistant-chip)');
    await this.patchSettings({ reasoningEffort: value });
  }

  /** After a pick the menu is gone: keyboard focus goes back to the chip that opened it. */
  private focusChip(selector: string): void {
    this.hostEl.nativeElement.querySelector<HTMLElement>(selector)?.focus();
  }

  editEfforts(): void {
    this.effortMenu.set(false);
    this.state.openSettings('thinking');
  }

  /** Arrow keys / Home / End move between the items, Esc / Tab closes ("Myślenie" and "Asystent" menus). */
  onEffortMenuKey(event: KeyboardEvent): void {
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      event.stopPropagation();
      const chip = (event.currentTarget as HTMLElement).parentElement?.querySelector<HTMLElement>(
        '[aria-haspopup=menu]',
      );
      this.effortMenu.set(false);
      this.assistantMenu.set(false);
      this.compareMenu.set(false);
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

  async toggleWeb(): Promise<void> {
    await this.patchSettings({ webSearch: !this.webSearch() });
  }

  /** The "Komputer" chip: computer control (agent mode only; every action still asks). */
  readonly computerUse = computed(() => this.state.settings()?.computerUse === true);

  async toggleComputer(): Promise<void> {
    if (!this.agentOn()) return; // greyed out: the desktop tools come with the agent
    await this.patchSettings({ computerUse: !this.computerUse() });
  }

  /** Applies a settings change at once (optimistic), saves it, rolls back on failure. */
  private async patchSettings(patch: SettingsPatch): Promise<void> {
    const before = this.state.settings();
    if (before) this.state.setSettings({ ...before, ...patch } as AppSettings);
    try {
      this.state.setSettings(await this.tauri.saveSettings(patch));
    } catch (e) {
      if (before) this.state.setSettings(before);
      this.state.setError(String(e));
    }
  }

  /** `agent`: how the request goes out (default: the modes of the conversation on screen). */
  private async startReply(req: ChatRequest, agentRun?: boolean): Promise<void> {
    if (this.isShown(req.sessionId) || req.sessionId === this.state.sessionId()) {
      this.follow = true;
      this.waitSince.set(Date.now());
    }
    const s = this.state.settings();
    // Internet access alone also needs the tool loop (web_search / fetch_url).
    // Tools: agent mode, internet, or memory (`remember`).
    if (this.failedReply() === req.sessionId) this.failedReply.set(null);
    const agent =
      agentRun ?? (this.agentOn() || s?.webSearch === true || s?.memoryEnabled === true);
    this.beginRun(req.sessionId, agent);
    try {
      await (agent ? this.tauri.chatAgent(req) : this.tauri.chatStream(req));
    } catch (e) {
      if (this.isShown(req.sessionId)) this.chat.onFail(String(e));
      this.finishReply(req.sessionId);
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
    if (!sessionId || !this.busyHere() || this.stopping()) return;
    this.patchRun(sessionId, { stopping: true });
    try {
      await this.tauri.cancelChat(sessionId);
    } catch (e) {
      this.patchRun(sessionId, { stopping: false });
      this.chat.onFail(String(e));
    }
  }

  /** Request inspector open: the session's requests (newest first); refreshed while one runs. */
  readonly inspector = signal<RequestEntry[] | null>(null);
  private inspectorTimer: ReturnType<typeof setTimeout> | null = null;

  async openInspector(): Promise<void> {
    const sid = this.state.sessionId();
    if (!sid) return;
    try {
      this.inspector.set(await this.tauri.requestLog(sid));
    } catch (e) {
      this.state.setError(String(e));
      return;
    }
    this.scheduleInspectorRefresh(sid);
  }

  private scheduleInspectorRefresh(sid: string): void {
    if (this.inspectorTimer) clearTimeout(this.inspectorTimer);
    this.inspectorTimer = null;
    if (!this.inspector()?.some((e) => !e.done)) return;
    this.inspectorTimer = setTimeout(async () => {
      if (this.inspector() === null) return;
      const entries = await this.tauri.requestLog(sid).catch(() => null);
      if (entries && this.inspector() !== null) this.inspector.set(entries);
      this.scheduleInspectorRefresh(sid);
    }, 1000);
  }

  closeInspector(): void {
    this.inspector.set(null);
    if (this.inspectorTimer) clearTimeout(this.inspectorTimer);
    this.inspectorTimer = null;
  }

  /** The agent's plan for the current task (`update_plan`), shown above the composer. */
  /** The agent's plan, only while it works here: a finished reply leaves no stale plan behind. */
  readonly plan = computed(() =>
    this.busyHere() ? currentPlan(this.chat.messages(), this.chat.liveTools()) : null,
  );
  readonly planTool = PLAN_TOOL;

  /** Background processes the agent started in this session ("Procesy" chip). */
  readonly processes = signal<ProcessInfo[]>([]);
  private processesTimer: ReturnType<typeof setInterval> | null = null;

  async refreshProcesses(sid: string): Promise<void> {
    const list = await this.tauri.sessionProcesses(sid).catch(() => null);
    if (list && sid === this.state.sessionId()) this.processes.set(list);
  }

  /** While the panel is open its times and last lines follow the processes. */
  onProcessesOpen(open: boolean): void {
    if (this.processesTimer) clearInterval(this.processesTimer);
    this.processesTimer = null;
    const sid = this.state.sessionId();
    if (!open || !sid) return;
    void this.refreshProcesses(sid);
    this.processesTimer = setInterval(() => void this.refreshProcesses(sid), 2000);
  }

  async stopProcess(id: string): Promise<void> {
    const sid = this.state.sessionId();
    if (!sid) return;
    try {
      await this.tauri.stopProcess(sid, id);
    } catch (e) {
      this.state.setError(String(e));
    }
    await this.refreshProcesses(sid);
  }

  copyInspected(text: string): void {
    void copyText(text);
  }

  private readonly hostEl = inject<ElementRef<HTMLElement>>(ElementRef);
  /** False in a pane beside the focused one (side-by-side chats). */
  private readonly paneFocused = inject(PANE_FOCUSED, { optional: true }) ?? signal(true);

  /** Esc stops the reply — only while the chat is on screen (the router keeps it alive in the
   * background while Ustawienia, Pamięć or MCP is open; Esc there belongs to that view). */
  onEscape(): void {
    if (!this.hostEl.nativeElement.isConnected || !this.paneFocused()) return;
    // Esc closes the open inspector or comparison (their own handlers), not the reply
    if (this.inspector() !== null || this.compare() !== null) return;
    // the first Esc closes the search bar
    if (this.findOpen()) return this.findOpen.set(false);
    void this.stop();
  }

  /** "1 plik zmieniony" / "2 pliki zmienione" / "5 plików zmienionych" (file strip under an agent reply). */
  /** "1 plik", "3 pliki" — files waiting in the queue with a message. */
  filesCount(n: number): string {
    return t('chat.files-count', { count: n });
  }

  filesLabel(n: number): string {
    return t('chat.files-changed', { count: n });
  }

  /** Assistant turns that only carried tool calls have nothing to show — unless the reply ended on
   * one (an error, Stop) and it holds the strip with the changed files. */
  isVisible(m: Message): boolean {
    return m.role !== 'assistant' || !!m.content || !!m.reasoning || !!m.checkpoint;
  }

  toolStatus(status: string): ToolCallStatus {
    return status === 'running' || status === 'error' || status === 'pending' ? status : 'done';
  }

  /** Answer from a "Czeka na zgodę" card. */
  decideTool(callId: string, decision: ToolDecision): void {
    const sessionId = this.pendingSession;
    if (!sessionId) return;
    this.tauri
      .resolveToolCall(sessionId, callId, decision)
      .catch((e) => this.chat.onFail(String(e)));
  }

  openSettings(): void {
    this.state.openSettings('generation');
  }

  /** " (4096)" — the current Max tokens setting, for the "cut off" note. */
  limitLabel(): string {
    const max = this.state.settings()?.maxTokens;
    return max ? ` (${max})` : '';
  }

  recheckConnection(): void {
    void this.connection.check();
  }

  /** The reply of `sessionId` ended; returns what it was (null: none ran). */
  private finishReply(sessionId: string): ReplyRun | null {
    const run = this.runs().get(sessionId) ?? null;
    this.streamed.delete(sessionId);
    this.state.setReplying(sessionId, false);
    if (run) {
      this.runs.update((m) => {
        const next = new Map(m);
        next.delete(sessionId);
        return next;
      });
    }
    return run;
  }

  /** A reply of `sessionId` runs in this pane. */
  private isPending(sessionId: string): boolean {
    return this.runs().has(sessionId);
  }

  private isShown(sessionId: string): boolean {
    return this.isPending(sessionId) && sessionId === this.state.sessionId();
  }

  /** Streamed text not shown yet: tokens arrive as separate events, the view updates per frame. */
  private pendingDelta = '';
  private pendingReasoning = '';
  private flushTimer: ReturnType<typeof setTimeout> | null = null;

  /** Session the buffered fragments belong to. */
  private pendingFor: string | null = null;

  private queue(sessionId: string, kind: 'delta' | 'reasoning', text: string): void {
    this.pendingFor = sessionId;
    if (kind === 'delta') this.pendingDelta += text;
    else this.pendingReasoning += text;
    this.flushTimer ??= setTimeout(() => this.flushStream(), frameDelay(this.liveBlocks.open));
  }

  /** Puts buffered fragments into the model (also before any event that must come after them). */
  private flushStream(): void {
    if (this.flushTimer) clearTimeout(this.flushTimer);
    this.flushTimer = null;
    // The user may have switched sessions since: those fragments belong elsewhere.
    if (this.pendingFor && this.isShown(this.pendingFor)) {
      if (this.pendingReasoning) this.chat.onReasoning(this.pendingReasoning);
      if (this.pendingDelta) this.chat.onDelta(this.pendingDelta);
    }
    this.pendingReasoning = this.pendingDelta = '';
  }

  private async listen(): Promise<void> {
    const [onChunk, onReasoning, onTool, onNotice, onDone, onError, onSteered] = [
      this.tauri.onChunk((p) => {
        const buf = this.streamed.get(p.sessionId);
        if (buf) buf.text += p.delta;
        if (this.isShown(p.sessionId)) this.queue(p.sessionId, 'delta', p.delta);
      }),
      this.tauri.onReasoning((p) => {
        const buf = this.streamed.get(p.sessionId);
        if (buf) buf.reasoning += p.delta;
        if (this.isShown(p.sessionId)) this.queue(p.sessionId, 'reasoning', p.delta);
      }),
      this.tauri.onAgentTool((p) => {
        const buf = this.streamed.get(p.sessionId);
        if (buf && !buf.at.has(p.callId)) {
          buf.at.set(p.callId, { live: buf.text.length, reasoning: buf.reasoning.length });
        }
        this.flushStream();
        if (this.isShown(p.sessionId)) this.chat.onAgentTool(p);
        if (PROCESS_TOOLS.includes(p.name) && p.status !== 'running' && p.status !== 'pending') {
          void this.refreshProcesses(p.sessionId);
        }
      }),
      this.tauri.onAgentNotice((p) => {
        this.flushStream();
        if (this.isShown(p.sessionId)) this.chat.onAgentNotice(p.message);
      }),
      this.tauri.onDone((p) => {
        this.flushStream();
        if (!this.isPending(p.sessionId)) return;
        const shown = this.isShown(p.sessionId);
        const run = this.finishReply(p.sessionId);
        const agent = !!run?.agent;
        if (!shown) {
          // Ended in the background: its queue still goes out (the history loads on return).
          void this.afterReply(p.sessionId, p.cancelled, run);
          return;
        }
        if (agent) {
          // The stored transcript (tool calls, results, answer) is the source of truth.
          void this.load(p.sessionId).then(() => this.afterReply(p.sessionId, p.cancelled, run));
        } else {
          this.chat.onDone(
            p.fullText,
            p.cancelled,
            p.reasoning,
            p.reasoningMs,
            this.state.model() || null,
            p.stats ?? null,
          );
          void this.refreshVersions(p.sessionId);
          void this.refreshSummary(p.sessionId);
          void this.afterReply(p.sessionId, p.cancelled, run);
        }
      }),
      this.tauri.onError((p) => {
        this.flushStream();
        if (!this.isPending(p.sessionId)) return;
        // The server may have gone away: check it (a failure starts retrying in the background).
        if (this.connection.status()?.ok) void this.connection.check();
        const shown = this.isShown(p.sessionId);
        if (shown) this.chat.onFail(p.message);
        const run = this.finishReply(p.sessionId);
        if (shown) {
          this.failedReply.set(p.sessionId);
          // What was done before the error is stored: steps, partial text, the changed files.
          void this.load(p.sessionId).then(() => {
            const here = this.state.sessionId() === p.sessionId;
            if (here && !this.busyHere()) this.chat.onFail(p.message);
          });
        }
        // After an error nothing goes out by itself: queued messages return to the input.
        void this.afterReply(p.sessionId, true, run);
      }),
      this.tauri.onAgentSteered((p) => {
        if (this.isPending(p.sessionId)) this.queued.taken(p.sessionId, p.count);
      }),
    ];
    const fns = await Promise.all([
      onChunk,
      onReasoning,
      onTool,
      onNotice,
      onDone,
      onError,
      onSteered,
    ]);
    this.unlistens.push(...fns);
    this.destroyRef.onDestroy(() => {
      this.unlistens.forEach((u) => u());
      // A closed pane no longer hears its replies end: the sidebar must not mark them forever.
      for (const sid of this.runs().keys()) this.state.setReplying(sid, false);
      if (this.flushTimer) clearTimeout(this.flushTimer);
      if (this.processesTimer) clearInterval(this.processesTimer);
      clearTimeout(this.foundTimer);
    });
  }

  /** Rendered Markdown by source text: a message is parsed once, and the same object means
   * Angular does not rewrite its `innerHTML` (which would also drop the user's selection). */
  private readonly rendered = new Map<string, SafeHtml>();

  /**
   * Markdown as HTML for `[innerHTML]`. `MarkdownService` already sanitizes it with DOMPurify
   * (allow-list); Angular's own sanitizer would also strip the code panel's copy button.
   */
  render(markdownText: string): SafeHtml {
    let html = this.rendered.get(markdownText);
    if (!html) {
      html = this.sanitizer.bypassSecurityTrustHtml(this.markdown.render(markdownText));
      if (this.rendered.size >= RENDER_CACHE_SIZE) {
        // Map keeps insertion order: drop the oldest entry.
        this.rendered.delete(this.rendered.keys().next().value!);
      }
      this.rendered.set(markdownText, html);
    }
    return html;
  }

  /**
   * The reply in flight in the order it arrived (thinking → tools → thinking …). Finished pieces go
   * through the `render` cache; of the last one, still growing, only the open block is parsed again
   * (`LiveBlocks`) — parsing and replacing a long answer 30 times a second blocks the window.
   */
  private readonly liveBlocks = new LiveBlocks((md) =>
    this.sanitizer.bypassSecurityTrustHtml(this.markdown.render(md)),
  );

  readonly liveParts = computed(() => {
    const segments = this.chat.liveSegments();
    const writing = !!this.chat.live();
    return segments.map((seg, i) => {
      const last = i === segments.length - 1;
      // In agent mode a call written as text runs as a tool; it is not part of the answer.
      const text = this.pendingAgent ? hideToolCallText(seg.text) : seg.text.trim() ? seg.text : '';
      const blocks = last ? this.liveBlocks.update(text) : text ? [this.render(text)] : [];
      return {
        reasoning: seg.reasoning,
        // Still thinking: the newest reasoning block is open until the answer starts.
        thinking: last && !writing,
        blocks,
        tools: seg.tools.filter((t) => t.name !== PLAN_TOOL),
      };
    });
  });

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
    return this.state.model() || t('chat.assistant');
  }

  /** Polish role names for the bubble label; assistant replies carry the model name. */
  roleLabel(m: Message): string {
    if (m.role === 'tool') {
      return m.toolName ?? t('subtask.a-tool');
    }
    switch (m.role) {
      case 'user':
        return t('chat.user');
      case 'assistant':
        return m.model || t('chat.assistant');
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
    // Links in model output open in the browser; navigating the app window would lose the UI.
    const link = target?.closest?.('a[href]') as HTMLAnchorElement | null;
    if (link) {
      event.preventDefault();
      if (/^https?:/i.test(link.href)) void this.tauri.openUrl(link.href).catch(() => undefined);
      return;
    }
    const preview = target?.closest?.('button.code-preview') as HTMLButtonElement | null;
    if (preview) {
      const block = preview.closest('.code-block');
      const kind = artifactKind(block?.querySelector('.code-lang')?.textContent ?? '');
      if (kind) {
        this.artifactOpener = preview;
        void this.openArtifact(kind, block?.querySelector('pre code')?.textContent ?? '');
      }
      return;
    }
    const btn = target?.closest?.('button.code-copy') as HTMLButtonElement | null;
    if (!btn) {
      return;
    }
    const codeEl = btn.closest('.code-block')?.querySelector('pre code');
    const text = codeEl?.textContent ?? '';
    void copyText(text);
    btn.setAttribute('aria-label', t('chat.copied'));
    window.setTimeout(() => btn.setAttribute('aria-label', t('artifact.copy')), 1500);
  }

  /** Builds the preview page (Mermaid drawn first) and hands it to the sandboxed frame. */
  async openArtifact(kind: ArtifactKind, code: string): Promise<void> {
    const seq = ++this.artifactSeq;
    this.artifact.set({ kind, code, url: null, error: null });
    let url: string | null = null;
    let error: string | null = null;
    try {
      const body = kind === 'mermaid' ? await renderMermaid(code) : code;
      url = await this.tauri.putArtifact(previewDocument(kind, body));
    } catch (e) {
      error =
        (e instanceof Error ? e.message : String(e)).split(/\r?\n/)[0] || t('chat.unknown-error');
    }
    if (seq === this.artifactSeq && this.artifact()?.code === code)
      this.artifact.set({ kind, code, url, error });
  }

  reloadArtifact(): void {
    const a = this.artifact();
    if (a) void this.openArtifact(a.kind, a.code);
  }

  copyArtifact(): void {
    const a = this.artifact();
    if (a) void copyText(a.code);
  }

  saveArtifact(): void {
    const a = this.artifact();
    if (!a) return;
    this.tauri.saveArtifact(a.kind, a.code).catch((e) => this.state.setError(String(e)));
  }

  closeArtifact(): void {
    this.artifact.set(null);
    this.artifactSeq++;
    const opener = this.artifactOpener;
    this.artifactOpener = null;
    if (opener?.isConnected) opener.focus();
  }

  onSubmit(event: Event): void {
    event.preventDefault();
    void this.send();
  }

  onInput(event: Event): void {
    const el = event.target;
    this.textInput.set(el instanceof HTMLTextAreaElement ? el.value : '');
    this.countDraft(this.textInput());
    this.updateSuggest(
      el instanceof HTMLTextAreaElement ? el.selectionStart : this.textInput().length,
    );
  }

  /** What the built-in "/init" in the composer still needs before it can write the project file. */
  readonly initNote = computed(() => {
    if (!this.textInput().trimStart().startsWith(t('chat.init-prompt'))) return null;
    if (!this.state.project()) return t('chat.init-no-project');
    if (!this.agentOn()) return t('chat.init-no-agent');
    return this.readOnly() ? t('chat.init-read-only') : null;
  });

  /** Opens, filters or closes the "@" / "/" list for the word under the caret. */
  private updateSuggest(caret: number): void {
    const seq = ++this.suggestSeq;
    const token = activeToken(this.textInput(), caret);
    if (!token) {
      this.suggest.set(null);
      return;
    }
    if (token.kind === '/') {
      const init = { name: 'init', text: t('chat.init-prompt'), detail: t('chat.init-detail') };
      const show = () => {
        const others = [...kitPrompts(this.kit()), init];
        const prompts = withBuiltins(this.state.settings()?.prompts ?? [], others);
        const items = matchPrompts(prompts, token.query).map((p) => ({
          label: '/' + p.name,
          detail: p.detail ?? p.text,
          value: p.text,
        }));
        this.showSuggest({ token, items, empty: t('chat.suggest-no-prompts') });
      };
      show();
      // The list opens with what is known; files added since then join it (read on the bare "/").
      if (!token.query) {
        const before = JSON.stringify(this.kit());
        void this.refreshKit().then(() => {
          const open = seq === this.suggestSeq && this.suggest();
          if (open && JSON.stringify(this.kit()) !== before) show();
        });
      }
      return;
    }
    const dir = this.state.project();
    if (!dir) {
      this.showSuggest({ token, items: [], empty: t('chat.suggest-no-project') });
      return;
    }
    this.tauri.projectFiles(dir, token.query).then(
      (files) => {
        if (seq !== this.suggestSeq) return;
        const items = files.map((f) => ({ label: f, detail: '', value: f }));
        this.showSuggest({ token, items, empty: t('chat.suggest-no-files') });
      },
      () => seq === this.suggestSeq && this.suggest.set(null),
    );
  }

  private showSuggest(s: Suggestions): void {
    this.suggest.set(s);
    this.suggestIndex.set(0);
  }

  /** ↑↓ move, Tab picks, Esc closes (Enter is handled in onEnter). */
  onComposerKey(event: KeyboardEvent): void {
    const s = this.suggest();
    if (!s) return;
    const n = s.items.length;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.suggest.set(null);
    } else if (event.key === 'ArrowDown' && n) {
      event.preventDefault();
      this.suggestIndex.set((this.suggestIndex() + 1) % n);
    } else if (event.key === 'ArrowUp' && n) {
      event.preventDefault();
      this.suggestIndex.set((this.suggestIndex() - 1 + n) % n);
    } else if (event.key === 'Tab' && n) {
      event.preventDefault();
      this.pickSuggestion(this.suggestIndex());
    }
  }

  pickSuggestion(index: number): void {
    const s = this.suggest();
    const item = s?.items[index];
    if (!s || !item) return;
    const { text, caret } = applySuggestion(this.textInput(), s.token, item.value);
    this.textInput.set(text);
    this.suggest.set(null);
    this.countDraft(text);
    const el = this.composerInput()?.nativeElement;
    if (el) {
      el.value = text;
      el.focus();
      el.setSelectionRange(caret, caret);
    }
  }

  onEnter(event: Event): void {
    if (event instanceof KeyboardEvent) {
      if (event.shiftKey) return;
      if (this.suggest()?.items.length && !event.ctrlKey && !event.metaKey) {
        event.preventDefault();
        this.pickSuggestion(this.suggestIndex());
        return;
      }
      event.preventDefault();
      if (!this.awaiting()) {
        void this.send();
        return;
      }
      // The reply runs in another conversation: nothing to queue or steer here.
      if (!this.busyHere()) return;
      // The signal may go '' → text → '' between two renders: clear the element itself too.
      if (event.target instanceof HTMLTextAreaElement && this.textInput().trim())
        event.target.value = '';
      if (event.ctrlKey || event.metaKey) {
        void this.sendNow();
      } else {
        this.queueDraft();
      }
    }
  }

  /** Enter while the model answers: the draft waits and goes out after the reply. */
  private queueDraft(): void {
    const sessionId = this.pendingSession;
    if (!sessionId || !this.files.ready()) return;
    if (this.queued.add(sessionId, this.textInput(), false, this.files.items())) {
      this.clearDraft();
      this.files.clear();
    }
  }

  /**
   * Ctrl+Enter while the model answers: the running agent gets it at its next step
   * (steering); a plain reply is stopped and the message goes out right away.
   */
  private async sendNow(): Promise<void> {
    const text = this.textInput().trim();
    const sessionId = this.pendingSession;
    const files = this.files.items();
    if ((!text && !files.length) || !sessionId || !this.files.ready()) return;
    // A running agent takes only text: a message with files waits for the reply instead.
    if (this.pendingAgent && files.length) {
      this.queueDraft();
      return;
    }
    this.clearDraft();
    this.files.clear();
    if (!this.pendingAgent) {
      this.queued.add(sessionId, text, false, files);
      this.patchRun(sessionId, { sendAfterStop: true });
      await this.stop();
      return;
    }
    const id = this.queued.add(sessionId, text, true);
    const taken = await this.tauri.steerChat(sessionId, text).catch(() => false);
    // No run takes it any more (it was finishing): it goes out after the reply instead.
    if (!taken) this.queued.unsteer(id);
  }

  /**
   * „Wyślij teraz” on a waiting message: the running agent gets it at its next step; a plain reply
   * is stopped and the queue goes out right away. A message with files stays (the agent takes text only).
   */
  async sendQueuedNow(id: number): Promise<void> {
    const q = this.queued.items().find((i) => i.id === id);
    const sessionId = this.pendingSession;
    if (!q || q.steered || !sessionId || q.sessionId !== sessionId) return;
    if (!this.pendingAgent) {
      this.patchRun(sessionId, { sendAfterStop: true });
      await this.stop();
      return;
    }
    if (q.files.length) return;
    this.queued.steer(id);
    const taken = await this.tauri.steerChat(sessionId, q.text).catch(() => false);
    if (!taken) this.queued.unsteer(id);
  }

  /** Unsent drafts (text + files) of the other conversations of this pane, by session id ('' = new chat). */
  private readonly drafts = new Map<string, { text: string; files: PendingAttachment[] }>();
  /** Whose draft the composer shows now (undefined before the first session). */
  private draftKey: string | undefined;
  /** `send()` created the session: the composer's draft moves with it. */
  private carryDraft = false;

  /** Session change: the composer keeps the old conversation's draft aside and shows the new one's. */
  private swapDraft(key: string): void {
    const prev = this.draftKey;
    if (prev !== undefined && prev !== key) this.saveDraft();
    this.draftKey = key;
    if (prev === key) return;
    if (prev === undefined) {
      // The window (or the app) was started again: what was being written comes back.
      if (!this.textInput()) this.textInput.set(readDraft(key));
      this.countDraft(this.textInput());
      return;
    }
    if (this.carryDraft) {
      this.carryDraft = false;
      writeDraft(prev, '');
      return;
    }
    const text = this.textInput();
    const files = this.files.items();
    if (text.trim() || files.length) this.drafts.set(prev, { text, files });
    else this.drafts.delete(prev);
    const next = this.drafts.get(key);
    this.drafts.delete(key);
    this.textInput.set(next?.text ?? readDraft(key));
    this.suggest.set(null);
    this.countDraft(this.textInput());
    this.files.clear();
    if (next) this.files.restore(next.files);
  }

  private draftTimer: ReturnType<typeof setTimeout> | undefined;

  /** Writes the composer's text down under its conversation (see `core/drafts.ts`). */
  private saveDraft(): void {
    clearTimeout(this.draftTimer);
    if (this.draftKey !== undefined) writeDraft(this.draftKey, this.textInput());
  }

  private clearDraft(): void {
    this.textInput.set('');
    this.saveDraft();
    this.suggest.set(null);
    this.countDraft('');
  }

  /** After a reply: the queue goes out as the next message — unless the user stopped the reply. */
  private async afterReply(
    sessionId: string,
    cancelled: boolean,
    run: ReplyRun | null,
  ): Promise<void> {
    const sendQueued = !cancelled || !!run?.sendAfterStop;
    const queued = this.queued.drain(sessionId);
    if (!queued) return;
    const { text, files } = queued;
    const shown = sessionId === this.state.sessionId();
    if (!sendQueued) {
      this.returnToDraft(sessionId, text, files);
      return;
    }
    if (shown) {
      this.follow = true;
      this.chat.push('user', text, this.echoOf(files));
    }
    const attachments = files.map((a) => a.input);
    const model = shown
      ? this.state.model()
      : this.state.sessionList().find((x) => x.id === sessionId)?.model || this.state.model();
    await this.startReply(
      { sessionId, message: text, model, ...(attachments.length ? { attachments } : {}) },
      run?.agent,
    );
  }

  /** Queued messages that will not go out return to their conversation's draft. */
  private returnToDraft(sessionId: string, text: string, files: PendingAttachment[]): void {
    if (sessionId === this.state.sessionId()) {
      const draft = this.textInput().trim();
      if (text)
        this.textInput.set(
          draft
            ? `${text}

${draft}`
            : text,
        );
      this.countDraft(this.textInput());
      this.files.restore(files);
      return;
    }
    const saved = this.drafts.get(sessionId);
    const old = saved?.text.trim() ?? '';
    this.drafts.set(sessionId, {
      text:
        old && text
          ? `${text}

${old}`
          : text || old,
      files: [...files, ...(saved?.files ?? [])],
    });
    writeDraft(sessionId, this.drafts.get(sessionId)?.text ?? '');
  }
}
