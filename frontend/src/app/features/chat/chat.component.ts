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
import { ContextMenuService, MENU_ICONS, MenuEntry } from '../../core/context-menu';
import { PlanPanelComponent } from '../../shared/ui/plan-panel/plan-panel.component';
import { PLAN_TOOL, currentPlan } from './plan';
import { CommonModule } from '@angular/common';
import { TauriService } from '../../core/tauri.service';
import { MarkdownService } from '../../core/markdown.service';
import {
  AppState,
  PANE_FOCUSED,
  folderFields,
  sessionFolders,
  folderName,
} from '../../core/app-state';
import { ChatModel } from './chat.model';
import { AttachmentsModel, PendingAttachment, charsLabel, sizeLabel } from './attachments.model';
import { LiveUsage, contextUsage, shortTokens, statsLabel } from './stats';
import { waitingLabel } from './waiting';
import { AttachmentChipComponent } from '../../shared/ui/attachment-chip/attachment-chip.component';
import { ImageViewerComponent } from '../../shared/ui/image-viewer/image-viewer.component';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { DictateButtonComponent } from '../../shared/ui/dictate-button/dictate-button.component';
import { SpeechService } from '../../core/speech';
import { applySuggestion } from './suggest';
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
  AttachmentCheck,
  AttachmentInfo,
  ChatRequest,
  Message,
  RestoreReport,
  SessionSummary,
  ToolDecision,
} from '../../core/types';
import { FileChangesComponent } from '../../shared/ui/file-changes/file-changes.component';
import { sourcesByAnswer } from './sources';
import { contextLabel, contextPaths } from './context-files';
import { frameDelay, LiveBlocks } from './live-blocks';
import { hideToolCallText } from './live-text';
import { MessageQueue } from './queue.model';
import { centerInView } from '../../core/scroll';
import { FindBarComponent } from './find-bar.component';
import { CompareDialogComponent } from '../../shared/ui/compare-dialog/compare-dialog.component';
import { ArtifactPanelComponent } from '../../shared/ui/artifact-panel/artifact-panel.component';
import { artifactKind } from './artifact';
import { ArtifactModel } from './artifact.model';
import { ChangesModel, restoreConflictText, restoreNoteText } from './changes.model';
import { ComposerContextComponent, ContextMeter } from './composer-context.component';
import { InspectorModel } from './inspector.model';
import { ModeModel } from './mode.model';
import { ToolsMenuComponent } from '../../shared/ui/tools-menu/tools-menu.component';
import { ProcessesModel } from './processes.model';
import { ProjectModel } from './project.model';
import { RepliesModel, ReplyRun } from './replies.model';
import { SubtasksModel } from './subtasks.model';
import { SuggestModel } from './suggest.model';
import { VersionsModel } from './versions.model';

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
/** Rendered texts kept besides the messages on screen (edits, versions, the chat opened before). */
const RENDER_CACHE_SIZE = 500;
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

import { SubtaskCardComponent } from '../../shared/ui/subtask-card/subtask-card.component';
import { SUBTASK_TOOL, isWorking } from './subtask';
import { MessageEditorComponent } from './message-editor.component';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { fmt, t } from '../../core/i18n/i18n';
@Component({
  imports: [
    ToolsMenuComponent,
    TranslatePipe,
    ArtifactPanelComponent,
    CompareDialogComponent,
    ComposerContextComponent,
    AttachmentChipComponent,
    ConfirmDialogComponent,
    DictateButtonComponent,
    ImageViewerComponent,
    CommonModule,
    ConnectionWarningComponent,
    ErrorBannerComponent,
    FileChangesComponent,
    FindBarComponent,
    ReasoningBlockComponent,
    RequestInspectorComponent,
    MessageEditorComponent,
    PlanPanelComponent,
    ToolCallCardComponent,
    SubtaskCardComponent,
  ],
  selector: 'app-chat',
  templateUrl: './chat.component.html',
  styleUrl: './chat.component.scss',
  host: {
    '(document:keydown.escape)': 'onEscape()',
    '(window:focus)': 'project.refreshBranches()',
  },
})
export class ChatComponent {
  protected readonly state = inject(AppState);
  private readonly tauri = inject(TauriService);
  private readonly markdown = inject(MarkdownService);
  private readonly destroyRef = inject(DestroyRef);

  readonly chat = new ChatModel();
  readonly speech = inject(SpeechService);
  readonly speakIcon = MENU_ICONS.speak;
  private readonly fail = (message: string) => this.chat.onFail(message);
  private readonly replies = new RepliesModel(this.state);
  readonly project = new ProjectModel(this.state, this.tauri, () => this.busyHere(), this.fail);
  readonly modes = new ModeModel(this.state, this.tauri, this.fail);
  readonly processes = new ProcessesModel(this.state, this.tauri);
  readonly inspector = new InspectorModel(this.state, this.tauri);
  readonly artifact = new ArtifactModel(this.state, this.tauri);
  readonly changes = new ChangesModel(this.state, this.tauri, this.fail);
  readonly subtasks = new SubtasksModel(this.state, this.tauri, this.fail);
  readonly versions = new VersionsModel(this.state, this.tauri, {
    busy: () => this.awaiting(),
    messages: () => this.chat.messages(),
    host: () => this.hostEl.nativeElement,
    load: (sessionId) => this.load(sessionId),
    render: (markdown) => this.render(markdown),
    resend: (ordinal, text, model) => this.resend(ordinal, text, model),
    fail: this.fail,
  });
  readonly suggest = new SuggestModel(this.state, this.tauri, this.project, (i) =>
    this.pickSuggestion(i),
  );
  /** Files picked for the next message. */
  readonly files = new AttachmentsModel((input) =>
    this.tauri.inspectAttachment(input, this.state.model()),
  );
  /** Image thumbnails by attachment id (history: loaded from the backend; echo: local preview). */
  readonly thumbs = signal<ReadonlyMap<number, string>>(new Map());
  private readonly thumbsAsked = new Set<number>();
  /** The picture of a sent message shown enlarged. */
  readonly zoomed = signal<{ src: string; name: string } | null>(null);
  readonly statsLabel = statsLabel;
  readonly projectName = folderName;
  /** Number of the latest context-window question (older answers are dropped). */
  private limitAsked = 0;
  /** Context window of the active model (null = unknown). */
  readonly contextLimit = signal<number | null>(null);
  /** Usage of the latest model call of each running reply (agent steps), by session. */
  private readonly liveUsage = signal<ReadonlyMap<string, LiveUsage>>(new Map());
  /**
   * Warnings of each chat's last reply (context too small, turns left out, MCP server down):
   * kept under the reply once it ended, until the next question of that chat.
   */
  private readonly notes = signal<ReadonlyMap<string, readonly string[]>>(new Map());
  /** The kept warnings of the chat on screen (shown while no reply of its own runs). */
  readonly keptNotes = computed(() => {
    const id = this.state.sessionId();
    return (id && !this.busyHere() && this.notes().get(id)) || [];
  });
  /** Tokens the conversation takes, and whether part of it is an estimate (see `contextUsage`). */
  readonly usage = computed(() => {
    const sid = this.state.sessionId();
    const live = (sid && this.liveUsage().get(sid)) || null;
    return contextUsage(this.chat.messages(), this.summary(), live);
  });
  readonly contextUsed = computed(() => this.usage()?.tokens ?? null);
  readonly contextPercent = computed(() => {
    const used = this.contextUsed();
    const limit = this.contextLimit();
    return used != null && limit ? Math.min(100, Math.round((used / limit) * 100)) : null;
  });
  /** Meter text: short numbers ("10,7k + 6 / 262k"); the exact ones go to `ctxExact`. */
  readonly ctxShort = computed(() => {
    const draft = this.draftTokens();
    const limit = this.contextLimit();
    if (this.contextUsed() == null && !draft) return '';
    return (
      (this.usage()?.approx ? '≈ ' : '') +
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
    if (this.contextUsed() == null && !draft) return t('chat.ctx-unknown');
    const counted = limit
      ? t('chat.ctx-of', { used, limit: fmt(limit), percent: this.contextPercent() ?? 0 })
      : t('chat.ctx-no-limit', { used });
    const base = this.usage()?.approx ? t('chat.ctx-approx', { base: counted }) : counted;
    return draft ? t('chat.ctx-draft', { base, draft }) : base;
  });
  readonly contextMeter = computed((): ContextMeter | null =>
    this.contextUsed() != null || this.draftTokens() != null || this.canCompact()
      ? {
          percent: this.contextPercent(),
          short: this.ctxShort(),
          exact: this.ctxExact(),
          canCompact: this.canCompact(),
          compacting: this.compacting(),
        }
      : null,
  );
  /** Ids for attachments of the local echo (negative: never clash with stored ones). */
  private localAttachmentId = -1;
  readonly textInput = signal('');
  /** A reply runs in the conversation on screen. */
  readonly awaiting = computed(() => {
    const sid = this.state.sessionId();
    return !!sid && this.replies.has(sid);
  });
  /** Stop requested for the conversation on screen; waiting for its `chat/done` (cancelled). */
  readonly stopping = computed(() => {
    const sid = this.state.sessionId();
    return !!sid && !!this.replies.of(sid)?.stopping;
  });
  readonly connection = inject(ConnectionModel);
  private readonly sanitizer = inject(DomSanitizer);
  /** Message whose „Kopiuj” was just clicked (shows „Skopiowano” for a moment). */
  readonly copiedId = signal<number | null>(null);
  /** The conversation on screen while its reply is in flight (else null). */
  private get pendingSession(): string | null {
    const sid = this.state.sessionId();
    return sid && this.replies.has(sid) ? sid : null;
  }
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
    return !!sid && !!this.replies.of(sid)?.agent;
  }
  /** The reply on screen is the agent's (only its queue can be passed on). */
  readonly agentReplyHere = computed(() => this.pendingAgent);
  /** Messages queued in the conversation on screen. */
  readonly queuedHere = computed(() => this.queued.of(this.state.sessionId()));

  /** Session created by `send()`; its (empty) history must not be loaded over the echo. */
  private freshSession: string | null = null;

  /** Arguments of every stored tool call, by call id (for history tool cards). */
  /** Web pages behind each answer (shown under it, see `sources.ts`). */
  readonly sources = computed(() => sourcesByAnswer(this.chat.messages()));

  /** The offered project mode, turned on by the user; typing goes on in the composer. */
  async acceptProjectOffer(): Promise<void> {
    await this.modes.setMode('project');
    this.composerInput()?.nativeElement.focus();
  }

  openSource(url: string): void {
    void this.tauri.openUrl(url).catch((e) => this.state.setError(String(e)));
  }

  readonly subtaskTool = SUBTASK_TOOL;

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

  /** Keep the newest content in view; off while the user reads earlier messages. */
  private follow = true;
  /** Height of the feed's content after the last render. */
  private feedHeight = 0;
  /** A search hit being shown: that message is marked for a moment (`.msg.found`). */
  readonly found = signal<number | null>(null);
  /** Ctrl+F bar over the feed (closed on session change). */
  readonly findOpen = signal(false);
  readonly feedEl = computed(() => this.feed()?.nativeElement);
  private readonly findBar = viewChild(FindBarComponent);
  /** Message to scroll into view after the next render. */
  private scrollTarget: number | null = null;
  private foundTimer: ReturnType<typeof setTimeout> | undefined;

  constructor() {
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
        const target = el.querySelector(`[data-msg-id="${this.scrollTarget}"]`);
        if (target) void centerInView(target);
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
      this.speech.stop();
      this.artifact.shown.set(null);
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
    // A file read or checked after the user moved on goes to its own conversation's draft.
    this.files.elsewhere = (owner, change) => {
      const saved = this.drafts.get(owner) ?? { text: readDraft(owner), files: [] };
      this.drafts.set(owner, { ...saved, files: change(saved.files) });
    };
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
        this.restoreNote.set(null);
        this.changes.open.set(new Set());
        void this.load(sid);
      } else {
        this.chat.reset();
      }
      if (sid) {
        void this.processes.refresh(sid);
      } else {
        this.processes.items.set([]);
      }
    });
    // A subtask session still working: this pane follows its run live (stream, tools, approvals, Stop).
    effect(() => {
      const sid = this.state.sessionId();
      if (!sid || !isWorking(this.state.subtasks()[sid]) || untracked(() => this.replies.has(sid)))
        return;
      untracked(() => {
        this.follow = true;
        this.replies.begin(sid, true); // the stored transcript is reloaded when it ends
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
      // A late answer for the model chosen before must not replace the current one's.
      const asked = ++this.limitAsked;
      this.tauri
        .modelContext(model)
        .then((n) => asked === this.limitAsked && this.contextLimit.set(n))
        .catch(() => asked === this.limitAsked && this.contextLimit.set(null));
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
    return this.attachmentDetail(a.size, a.check);
  }

  /** "umowa.pdf (3), README.md — Alpha (1)": documents whose parts went with a message. */
  contextNames(m: Message): string {
    return contextLabel(m.contextFiles ?? []);
  }

  contextTip(m: Message): string {
    const paths = contextPaths(m.contextFiles ?? []);
    return paths ? `${t('chat.context-files-tip')}\n\n${paths}` : t('chat.context-files-tip');
  }

  /** Fragments shown under a question („Pokaż użyte fragmenty”), by message id. */
  readonly usedFragments = signal<ReadonlyMap<number, string>>(new Map());

  async toggleFragments(m: Message): Promise<void> {
    const shown = new Map(this.usedFragments());
    if (shown.delete(m.id)) {
      this.usedFragments.set(shown);
      return;
    }
    try {
      const text = await this.tauri.messageContext(m.id);
      this.usedFragments.update((now) => new Map(now).set(m.id, text ?? ''));
    } catch (e) {
      this.fail(String(e));
    }
  }

  storedDetail(a: AttachmentInfo): string {
    return this.attachmentDetail(a.size, a);
  }

  private attachmentDetail(size: number, read: AttachmentCheck | null): string {
    if (read?.kind === 'image') return `${t('chat.attachment-image')} · ${sizeLabel(size)}`;
    const note = read?.excerpted
      ? t('chat.attachment-excerpted')
      : read?.truncated
        ? t('chat.attachment-truncated')
        : '';
    return `${charsLabel(read?.chars ?? 0)}${note} · ${sizeLabel(size)}`;
  }

  /** Without a session the first message creates one, so only text is required. */
  /** Messages typed while the model answers (Enter) or handed to the running agent (Ctrl+Enter). */
  readonly queued = new MessageQueue();

  canSend(): boolean {
    const hasContent = this.textInput().trim().length > 0 || this.files.items().length > 0;
    return hasContent && this.files.ready() && !this.awaiting();
  }

  /** The history of this session could not be read: shown with „Spróbuj ponownie”. */
  readonly historyFailed = signal<{ sessionId: string; error: string } | null>(null);
  /** The session whose history is on screen (a failed read of another one clears it). */
  private loadedSession: string | null = null;

  async load(sessionId: string): Promise<void> {
    let messages;
    try {
      messages = await this.tauri.getMessages(sessionId);
    } catch (e) {
      if (this.state.sessionId() !== sessionId) return;
      // What is on screen stays when it is this conversation; another one's never does.
      if (this.loadedSession !== sessionId) {
        this.chat.setHistory([]);
        this.loadedSession = null;
      }
      this.historyFailed.set({ sessionId, error: String(e) });
      return;
    }
    try {
      // Another conversation was opened meanwhile: this history is not for the screen.
      if (this.state.sessionId() !== sessionId) return;
      this.historyFailed.set(null);
      this.loadedSession = sessionId;
      this.chat.setHistory(messages);
      await this.takeUpRunningReply(sessionId);
      // An agent reply still running here: its cards so far existed only as events, which
      // this pane missed while it showed another session (a pending approval among them).
      // A reply still running here (the user comes back to it): what it wrote meanwhile.
      const cards =
        this.pendingAgent && this.pendingSession === sessionId
          ? await this.tauri.liveToolCalls(sessionId).catch(() => [])
          : [];
      if (this.isShown(sessionId)) {
        const buf = this.replies.streamed.get(sessionId) ?? {
          text: '',
          reasoning: '',
          at: new Map(),
        };
        this.chat.replay(this.showLive() ? buf : { ...buf, text: '' }, buf.at, cards);
      }
    } catch (e) {
      this.chat.onFail(String(e));
    }
    await Promise.all([this.versions.refresh(sessionId), this.refreshSummary(sessionId)]);
  }

  /**
   * A reply of this session still runs, started by a pane that was closed: this pane takes it
   * up — Stop works, new text shows, and its end reloads the stored history (as after an agent
   * reply).
   */
  private async takeUpRunningReply(sessionId: string): Promise<void> {
    if (this.justEnded.delete(sessionId) || this.replies.has(sessionId)) return;
    let running = false;
    try {
      running = await this.tauri.replyRunning(sessionId);
    } catch {
      return; // no answer: nothing to take up
    }
    if (running && this.state.sessionId() === sessionId && !this.replies.has(sessionId)) {
      this.replies.begin(sessionId, true);
      this.replies.patch(sessionId, { known: true });
    }
  }

  /** The reply ended: its stored messages carry the counts now. */
  private dropLiveUsage(sessionId: string): void {
    if (!this.liveUsage().has(sessionId)) return;
    this.liveUsage.update((m) => {
      const next = new Map(m);
      next.delete(sessionId);
      return next;
    });
  }

  /** Sessions whose reply just ended here: the history load that follows takes nothing up. */
  private readonly justEnded = new Set<string>();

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

  /** Ustawienia → „Pokazuj tekst w trakcie generowania” (`stream`): off = the answer shows
   * when it is complete; the request still streams, so Stop, cards and approvals work. */
  readonly showLive = computed(() => this.state.settings()?.stream !== false);

  /** A new chat for the first message is being created (`send` waits for nothing else). */
  private creating = false;

  async send(): Promise<void> {
    const text = this.textInput().trim();
    if (!this.canSend() || this.creating) return;
    const pending = this.files.items();
    let sessionId = this.state.sessionId();
    if (!sessionId) {
      // A second Enter while the chat is being created would make a second chat.
      this.creating = true;
      try {
        let session = await this.tauri.createSession(
          sessionTitle(text || pending.map((a) => a.name).join(', ')),
        );
        // The first message of a new chat already works in the chosen folders.
        const dirs = this.state.folders();
        if (dirs.length) {
          await this.tauri.setSessionFolders(session.id, dirs);
          session = { ...session, ...folderFields(dirs) };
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
        if (this.state.sessionInProject()) {
          await this.tauri.setSessionInProject(session.id, true);
          session = { ...session, inProject: true };
        }
        if (this.state.sessionLeanTools()) {
          await this.tauri.setSessionLeanTools(session.id, true);
          session = { ...session, leanTools: true };
        }
        const mcpOff = this.state.sessionMcpOff();
        if (mcpOff.length) {
          await this.tauri.setSessionMcpOff(session.id, mcpOff);
          session = { ...session, mcpOff };
        }
        const toolsOff = this.state.sessionToolsOff();
        if (toolsOff.length) {
          await this.tauri.setSessionToolsOff(session.id, toolsOff);
          session = { ...session, toolsOff };
        }
        const knowledge = this.state.sessionKnowledge();
        if (knowledge.length) {
          await this.tauri.setSessionKnowledge(session.id, knowledge);
          session = { ...session, knowledge };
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
      } finally {
        this.creating = false;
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

  /** Reply whose file changes wait for confirmation in the dialog. */
  readonly pendingRestore = signal<Message | null>(null);

  restoreMessage(m: Message): string {
    const files = m.checkpoint?.files ?? [];
    return t('chat.restore-message', { files: files.join(', ') });
  }

  /** Files of that reply changed later: left as they are, waiting for an explicit decision. */
  readonly restoreConflict = signal<{ m: Message; report: RestoreReport } | null>(null);
  /** What the last undo kept as copies or could not write. */
  readonly restoreNote = signal<string | null>(null);

  restoreConflictMessage(report: RestoreReport): string {
    return restoreConflictText(report);
  }

  /**
   * "Przywróć pliki" (no `force`): files changed after the reply stay and are offered in a second
   * dialog; "Cofnij mimo to" sends them as `force` (the backend keeps a copy of each first).
   */
  async confirmRestore(force: string[] = []): Promise<void> {
    const m = force.length ? this.restoreConflict()?.m : this.pendingRestore();
    const sessionId = this.state.sessionId();
    this.pendingRestore.set(null);
    this.restoreConflict.set(null);
    if (!m?.checkpoint || !sessionId) return;
    try {
      const report = await this.tauri.restoreCheckpoint(sessionId, m.checkpoint.id, force);
      await this.load(sessionId);
      this.restoreNote.set(restoreNoteText(report));
      if (report.conflicts.length) this.restoreConflict.set({ m, report });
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
      this.replies.begin(sessionId, true); // the stored message is the source of truth: reload on done
      await this.tauri.continueReply(sessionId, last.id, this.state.model());
    } catch (e) {
      this.chat.onFail(String(e));
      this.replies.finish(sessionId);
    }
  }

  /** "Rozgałęź": the conversation up to this reply continues in a new session. */
  async fork(m: Message): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId || this.awaiting()) return;
    try {
      const s = await this.tauri.forkSession(sessionId, m.id);
      this.state.addSession(s);
      this.state.setFolders(sessionFolders(s));
      if (s.model) this.state.setModel(s.model);
      this.state.sessionAgent.set(s.agent ?? null);
      this.state.sessionAssistant.set(s.assistant ?? null);
      this.state.sessionReadOnly.set(s.readOnly ?? false);
      this.state.sessionAutonomous.set(s.autonomous ?? false);
      this.state.sessionInProject.set(s.inProject ?? false);
      this.state.sessionLeanTools.set(s.leanTools ?? false);
      this.state.sessionMcpOff.set(s.mcpOff ?? []);
      this.state.sessionToolsOff.set(s.toolsOff ?? []);
      this.state.sessionKnowledge.set(s.knowledge ?? []);
      this.state.setSessionId(s.id);
    } catch (e) {
      this.chat.onFail(String(e));
    }
  }

  /** `agent`: how the request goes out (default: the modes of the conversation on screen). */
  private async startReply(req: ChatRequest, agentRun?: boolean): Promise<void> {
    if (this.notes().has(req.sessionId)) {
      this.notes.update((m) => {
        const next = new Map(m);
        next.delete(req.sessionId);
        return next;
      });
    }
    if (this.isShown(req.sessionId) || req.sessionId === this.state.sessionId()) {
      this.follow = true;
      this.waitSince.set(Date.now());
    }
    const s = this.state.settings();
    // Internet access alone also needs the tool loop (web_search / fetch_url).
    // Tools: agent mode, internet, or memory (`remember`).
    if (this.failedReply() === req.sessionId) this.failedReply.set(null);
    const agent =
      agentRun ?? (this.modes.agentOn() || s?.webSearch === true || s?.memoryEnabled === true);
    this.replies.begin(req.sessionId, agent, req.model || null);
    try {
      await (agent ? this.tauri.chatAgent(req) : this.tauri.chatStream(req));
      this.replies.patch(req.sessionId, { known: true });
    } catch (e) {
      if (this.isShown(req.sessionId)) this.chat.onFail(String(e));
      this.replies.finish(req.sessionId);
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
    this.replies.patch(sessionId, { stopping: true });
    try {
      const stopped = await this.tauri.cancelChat(sessionId);
      if (!stopped) await this.endedUnheard(sessionId);
    } catch (e) {
      this.replies.patch(sessionId, { stopping: false });
      this.chat.onFail(String(e));
    }
  }

  /**
   * Stop found nothing running: when the backend surely had this reply (and no longer has it),
   * it ended without this pane hearing `chat/done` — the stored history is the answer, and the
   * queue returns to the draft as after a Stop.
   */
  private async endedUnheard(sessionId: string): Promise<void> {
    if (!this.replies.of(sessionId)?.known) return; // not started yet: its own end will come
    if (await this.tauri.replyRunning(sessionId).catch(() => true)) return;
    const run = this.replies.finish(sessionId);
    if (!run) return;
    this.dropLiveUsage(sessionId);
    this.justEnded.add(sessionId);
    await this.load(sessionId);
    await this.afterReply(sessionId, true, run);
  }

  /** The agent's plan, only while it works here: a finished reply leaves no stale plan behind. */
  readonly plan = computed(() =>
    this.busyHere() ? currentPlan(this.chat.messages(), this.chat.liveTools()) : null,
  );
  readonly planTool = PLAN_TOOL;

  private readonly hostEl = inject<ElementRef<HTMLElement>>(ElementRef);
  /** False in a pane beside the focused one (side-by-side chats). */
  private readonly paneFocused = inject(PANE_FOCUSED, { optional: true }) ?? signal(true);

  /** Esc stops the reply — only while the chat is on screen (the router keeps it alive in the
   * background while Ustawienia, Pamięć or MCP is open; Esc there belongs to that view). */
  onEscape(): void {
    if (!this.hostEl.nativeElement.isConnected || !this.paneFocused()) return;
    // Esc closes the open inspector or comparison (their own handlers), not the reply
    if (this.inspector.entries() !== null || this.versions.dialog() !== null) return;
    // the first Esc closes the search bar
    if (this.findOpen()) return this.findOpen.set(false);
    if (this.speech.reading()) return this.speech.stop();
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

  private isShown(sessionId: string): boolean {
    return this.replies.has(sessionId) && sessionId === this.state.sessionId();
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
        const buf = this.replies.streamed.get(p.sessionId);
        if (buf) buf.text += p.delta;
        if (this.isShown(p.sessionId) && this.showLive()) this.queue(p.sessionId, 'delta', p.delta);
      }),
      this.tauri.onReasoning((p) => {
        const buf = this.replies.streamed.get(p.sessionId);
        if (buf) buf.reasoning += p.delta;
        if (this.isShown(p.sessionId)) this.queue(p.sessionId, 'reasoning', p.delta);
      }),
      this.tauri.onAgentTool((p) => {
        const buf = this.replies.streamed.get(p.sessionId);
        if (buf && !buf.at.has(p.callId)) {
          buf.at.set(p.callId, { live: buf.text.length, reasoning: buf.reasoning.length });
        }
        this.flushStream();
        if (this.isShown(p.sessionId)) this.chat.onAgentTool(p);
        if (PROCESS_TOOLS.includes(p.name) && p.status !== 'running' && p.status !== 'pending') {
          void this.processes.refresh(p.sessionId);
        }
      }),
      this.tauri.onAgentNotice((p) => {
        this.flushStream();
        if (this.isShown(p.sessionId)) this.chat.onAgentNotice(p.message);
        this.notes.update((m) =>
          new Map(m).set(p.sessionId, [...(m.get(p.sessionId) ?? []), p.message]),
        );
      }),
      this.tauri.onUsage((p) => {
        if (!this.replies.has(p.sessionId)) return;
        const live = { promptTokens: p.promptTokens, completionTokens: p.completionTokens ?? null };
        this.liveUsage.update((m) => new Map(m).set(p.sessionId, live));
      }),
      this.tauri.onDone((p) => {
        this.flushStream();
        this.dropLiveUsage(p.sessionId);
        if (!this.replies.has(p.sessionId)) return;
        const shown = this.isShown(p.sessionId);
        const run = this.replies.finish(p.sessionId);
        const agent = !!run?.agent;
        if (!shown) {
          // Ended in the background: its queue still goes out (the history loads on return).
          void this.afterReply(p.sessionId, p.cancelled, run);
          return;
        }
        if (agent) {
          // The stored transcript (tool calls, results, answer) is the source of truth; the
          // backend may not have let go of the reply yet, so this load takes nothing up.
          this.justEnded.add(p.sessionId);
          void this.load(p.sessionId).then(() => this.afterReply(p.sessionId, p.cancelled, run));
        } else {
          this.chat.onDone(
            p.fullText,
            p.cancelled,
            p.reasoning,
            p.reasoningMs,
            p.model || run?.model || this.state.model() || null,
            p.stats ?? null,
            { questionId: p.questionId, messageId: p.messageId },
          );
          void this.versions.refresh(p.sessionId);
          void this.refreshSummary(p.sessionId);
          void this.afterReply(p.sessionId, p.cancelled, run);
        }
      }),
      this.tauri.onError((p) => {
        this.flushStream();
        this.dropLiveUsage(p.sessionId);
        if (!this.replies.has(p.sessionId)) return;
        // The server may have gone away: check it (a failure starts retrying in the background).
        if (this.connection.status()?.ok) void this.connection.check();
        const shown = this.isShown(p.sessionId);
        if (shown) this.chat.onFail(p.message);
        const run = this.replies.finish(p.sessionId);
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
        if (this.replies.has(p.sessionId)) this.queued.taken(p.sessionId, p.count);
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
      for (const sid of this.replies.sessions()) this.state.setReplying(sid, false);
      // Queued messages would never go out: they return to their conversations' drafts.
      for (const sid of new Set(this.queued.items().map((i) => i.sessionId))) {
        const drained = this.queued.drain(sid);
        if (!drained?.text) continue;
        const old = readDraft(sid).trim();
        writeDraft(sid, old ? `${drained.text}\n\n${old}` : drained.text);
      }
      if (this.flushTimer) clearTimeout(this.flushTimer);
      this.processes.destroy();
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
      // Room for the whole conversation: with less, every change would render all of it again.
      const room = untracked(this.chat.messages).length + RENDER_CACHE_SIZE;
      // Map keeps insertion order: drop the oldest entries.
      for (const old of this.rendered.keys()) {
        if (this.rendered.size < room) break;
        this.rendered.delete(old);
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

  private readonly contextMenu = inject(ContextMenuService);

  /** Right click on a message: the same actions as its buttons (a working chat only copies). */
  onMessageMenu(event: MouseEvent, m: Message): void {
    const own: MenuEntry[] = [];
    if (m.content)
      own.push({
        label: t('menu.copy-message'),
        icon: MENU_ICONS.copy,
        run: () => this.copyMessage(m),
      });
    const idle = !this.busyHere();
    if (idle && m.role === 'user' && m.content)
      own.push({ label: t('chat.edit'), icon: MENU_ICONS.edit, run: () => this.startEdit(m) });
    if (m.role === 'assistant') {
      if (m.content && this.speech.voices().length)
        own.push({
          label: t(this.speech.reading() === String(m.id) ? 'speech.stop' : 'speech.read'),
          icon: MENU_ICONS.speak,
          run: () => this.speak(m),
        });
      if (idle && m.id === this.lastReplyId())
        own.push({
          label: t('menu.regenerate'),
          icon: MENU_ICONS.retry,
          run: () => this.regenerate(),
        });
      if (idle && m.content)
        own.push({ label: t('menu.fork'), icon: MENU_ICONS.fork, run: () => this.fork(m) });
      own.push({
        label: t('menu.inspect'),
        icon: MENU_ICONS.inspect,
        run: () => this.inspector.open(),
      });
    }
    this.contextMenu.openAt(event, own);
  }

  /** Reads a reply aloud, or stops reading it. */
  speak(m: Message): void {
    const voice = this.state.settings()?.speechVoice ?? '';
    this.speech.toggle(String(m.id), this.markdown.render(m.content), voice);
  }

  readonly transcribe = (audio: string) => this.tauri.transcribe(audio);

  /** Dictated text goes where the cursor is, with a space before it when needed. */
  insertDictated(words: string): void {
    const el = this.composerInput()?.nativeElement;
    const text = this.textInput();
    const at = el?.selectionStart ?? text.length;
    const before = text.slice(0, at);
    const added = (before && !/\s$/.test(before) ? ' ' : '') + words;
    const next = before + added + text.slice(el?.selectionEnd ?? at);
    this.textInput.set(next);
    this.countDraft(next);
    if (!el) return;
    el.value = next;
    el.focus();
    el.setSelectionRange(at + added.length, at + added.length);
  }

  /** „Kopiuj” under a reply: the whole answer as written by the model (Markdown). */
  copyMessage(m: Message): void {
    void copyText(m.content);
    this.copiedId.set(m.id);
    window.setTimeout(() => {
      if (this.copiedId() === m.id) this.copiedId.set(null);
    }, 1500);
  }

  /** Label of the reply being written: the model asked to write it. */
  liveLabel(): string {
    return (
      this.replies.of(this.state.sessionId())?.model || this.state.model() || t('chat.assistant')
    );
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
        this.artifact.opener = preview;
        void this.artifact.open(kind, block?.querySelector('pre code')?.textContent ?? '');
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

  onSubmit(event: Event): void {
    event.preventDefault();
    void this.send();
  }

  onInput(event: Event): void {
    const el = event.target;
    this.textInput.set(el instanceof HTMLTextAreaElement ? el.value : '');
    this.countDraft(this.textInput());
    this.suggest.update(
      this.textInput(),
      el instanceof HTMLTextAreaElement ? el.selectionStart : this.textInput().length,
    );
  }

  /** What the built-in "/init" in the composer still needs before it can write the project file. */
  readonly initNote = computed(() => {
    if (!this.textInput().trimStart().startsWith(t('chat.init-prompt'))) return null;
    if (!this.state.project()) return t('chat.init-no-project');
    if (!this.modes.agentOn()) return t('chat.init-no-agent');
    return this.modes.readOnly() ? t('chat.init-read-only') : null;
  });

  pickSuggestion(index: number): void {
    const s = this.suggest.shown();
    const item = s?.items[index];
    if (!s || !item) return;
    const { text, caret } = applySuggestion(this.textInput(), s.token, item.value);
    this.textInput.set(text);
    this.suggest.shown.set(null);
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
      if (this.suggest.shown()?.items.length && !event.ctrlKey && !event.metaKey) {
        event.preventDefault();
        this.pickSuggestion(this.suggest.index());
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

  /** Ctrl+Enter while the model answers: the reply is interrupted and the message goes out at once. */
  private async sendNow(): Promise<void> {
    const sessionId = this.pendingSession;
    if (!sessionId || !this.files.ready()) return;
    const id = this.queued.add(sessionId, this.textInput(), false, this.files.items());
    if (!id) return;
    this.clearDraft();
    this.files.clear();
    await this.sendQueuedNow(id);
  }

  /**
   * „Wyślij teraz”: stops the reply (also the agent's work, also when it is already stopping) and
   * sends this message, with its files, as soon as it ends. The rest of the queue waits on.
   */
  async sendQueuedNow(id: number): Promise<void> {
    const q = this.queued.items().find((i) => i.id === id);
    const sessionId = this.pendingSession;
    if (!q || !sessionId || q.sessionId !== sessionId) return;
    this.replies.patch(sessionId, { sendAfterStop: id });
    await this.stop();
  }

  /** „Przekaż agentowi”: the working agent reads the message at its next step (text only). */
  async steerQueued(id: number): Promise<void> {
    const q = this.queued.items().find((i) => i.id === id);
    const sessionId = this.pendingSession;
    if (!q || q.steered || q.files.length || !sessionId || q.sessionId !== sessionId) return;
    this.queued.steer(id);
    const taken = await this.tauri.steerChat(sessionId, q.text).catch(() => false);
    // No run takes it any more (it was finishing): it goes out after the reply instead.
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
    this.files.owner = key;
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
    this.suggest.shown.set(null);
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
    this.suggest.shown.set(null);
    this.countDraft('');
  }

  /** After a reply: the queue goes out as the next message — unless the user stopped the reply. */
  private async afterReply(
    sessionId: string,
    cancelled: boolean,
    run: ReplyRun | null,
  ): Promise<void> {
    const now = run?.sendAfterStop ? this.queued.take(sessionId, run.sendAfterStop) : null;
    const sendQueued = !cancelled || !!now;
    const queued = now ?? this.queued.drain(sessionId);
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
