import {
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import { CommonModule } from '@angular/common';
import { TauriService } from '../../core/tauri.service';
import { AppState, folderName } from '../../core/app-state';
import { ContextMenuService, MENU_ICONS } from '../../core/context-menu';
import type { Session } from '../../core/types';
import { ErrorBannerComponent } from '../../shared/ui/error-banner/error-banner.component';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { SessionsModel } from './sessions.model';
import { firstRows, groupSessions } from './session-groups';
import { isWorking } from '../chat/subtask';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { currentLanguage, t } from '../../core/i18n/i18n';
import { modKey } from '../../core/platform';

/**
 * Rows drawn at first and added per scroll to the end: thousands of rows with their buttons made
 * the window slow to start and heavy (3000 chats: 330 MB instead of 49 MB).
 */
export const ROWS_PAGE = 100;
/** How close to the end of the list (px) the next rows are drawn. */
const MORE_AT_PX = 600;
/** Conversations whose threads are folded away (`localStorage`). */
const COLLAPSED_KEY = 'lllm.collapsedSessions';

function readCollapsed(): Set<string> {
  try {
    const ids: unknown = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? '[]');
    return new Set(Array.isArray(ids) ? ids.filter((id) => typeof id === 'string') : []);
  } catch {
    return new Set();
  }
}

@Component({
  selector: 'app-sessions',
  standalone: true,
  imports: [TranslatePipe, CommonModule, ConfirmDialogComponent, ErrorBannerComponent],
  templateUrl: './sessions.component.html',
  styleUrl: './sessions.component.scss',
})
export class SessionsComponent {
  protected readonly mod = modKey;
  readonly model = new SessionsModel();
  /** Session waiting for the user's confirmation in the delete dialog. */
  readonly pendingDelete = signal<Session | null>(null);
  /** Result of the last export (path or error), shown under the list. */
  readonly exportNotice = signal<string | null>(null);
  /** Session whose title is being edited inline. */
  readonly editingId = signal<string | null>(null);
  private readonly collapsed = signal(readCollapsed());
  /** Threads (subtasks, task chats) of each conversation that has some. */
  private readonly threads = computed(() => {
    const list = this.model.list();
    const ids = new Set(list.map((s) => s.id));
    const out = new Map<string, Session[]>();
    for (const s of list)
      if (s.parentId && ids.has(s.parentId))
        out.set(s.parentId, [...(out.get(s.parentId) ?? []), s]);
    return out;
  });
  /** Sections of the list (pinned, then by date) and the rows in the order they are shown. */
  readonly groups = computed(() => {
    const folded = this.collapsed();
    return groupSessions(this.model.list()).map((g) => ({
      ...g,
      sessions: g.sessions.filter((s) => !s.parentId || !folded.has(s.parentId)),
    }));
  });
  readonly ordered = computed(() => this.groups().flatMap((g) => g.sessions));
  /** Rows drawn now (`ROWS_PAGE` more each time the list is scrolled near its end). */
  readonly shown = signal(ROWS_PAGE);
  readonly visibleGroups = computed(() => firstRows(this.groups(), this.shown()));
  /** Row that is the list's one Tab stop (roving tabindex); `null` = the open session, else the first. */
  private readonly focusedId = signal<string | null>(null);
  readonly tabStopId = computed(() => {
    const list = this.ordered();
    const pick = [this.focusedId(), this.model.selectedId()].find(
      (id) => id && list.some((s) => s.id === id),
    );
    return pick ?? list[0]?.id ?? null;
  });
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);

  /** Draws rows up to `index` (whole pages). True = they were not drawn yet. */
  private reveal(index: number): boolean {
    if (index < this.shown()) return false;
    this.shown.set(Math.ceil((index + 1) / ROWS_PAGE) * ROWS_PAGE);
    return true;
  }

  /** Scrolled near the end: the next rows. */
  onListScroll(list: HTMLElement): void {
    const near = list.scrollTop + list.clientHeight >= list.scrollHeight - MORE_AT_PX;
    if (near && this.shown() < this.ordered().length) this.reveal(this.shown());
  }

  constructor(
    private readonly tauri: TauriService,
    readonly state: AppState,
  ) {
    // A session started from the chat (first message without a session). Only `newSession`
    // is tracked: reading the list here would re-add the session after it gets deleted.
    effect(() => {
      const created = this.state.newSession();
      if (!created) return;
      untracked(() => {
        if (this.model.list().some((s) => s.id === created.id)) return;
        this.model.set([...this.model.list(), created]);
        this.model.select(created.id);
      });
    });
    // Agent mode / model / folders changed from the chat.
    effect(() => {
      const change = this.state.sessionPatch();
      if (change) untracked(() => this.model.patch(change.sessionId, change.patch));
    });
    // Conversations added by an import.
    effect(() => {
      if (this.state.sessionsReload() === 0) return;
      void this.reloadList();
    });
    // Titles for the headers of side-by-side panes.
    effect(() => {
      const list = this.model.list();
      untracked(() => this.state.sessionList.set(list));
    });
    // A session opened elsewhere (the search window) is marked in the list.
    effect(() => {
      const id = this.state.sessionId();
      if (id) untracked(() => this.model.select(id));
    });
    // A thread opened from elsewhere (search, its card, the task panel) unfolds its conversation —
    // once: folding it again afterwards stays.
    let revealed: string | null = null;
    effect(() => {
      const id = this.model.selectedId();
      const parent = this.model.list().find((s) => s.id === id)?.parentId;
      if (!parent || id === revealed) return;
      revealed = id;
      untracked(() => this.fold(parent, false));
    });
    // The marked row is drawn, however far down the list it is.
    effect(() => {
      const id = this.model.selectedId();
      const index = this.ordered().findIndex((s) => s.id === id);
      if (index >= 0) untracked(() => this.reveal(index));
    });
  }

  readonly openSearch = () => this.state.openSearch();

  threadCount(id: string): number {
    return this.threads().get(id)?.length ?? 0;
  }

  isFolded(id: string): boolean {
    return this.collapsed().has(id) && this.threads().has(id);
  }

  /** Folds the threads of conversation `id` away, or shows them again. */
  fold(id: string, on = !this.isFolded(id)): void {
    if (this.collapsed().has(id) === on) return;
    const next = new Set(this.collapsed());
    if (on) next.add(id);
    else next.delete(id);
    this.collapsed.set(next);
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...next]));
    } catch {
      // storage unavailable: folded until the window closes
    }
  }

  /** A reply or a subtask running in this row, or in a thread folded under it. */
  isBusy(id: string): boolean {
    return this.busyKind(id) !== null;
  }

  busyKind(id: string): 'working' | 'replying' | null {
    const shown = this.isFolded(id)
      ? [
          id,
          ...this.threads()
            .get(id)!
            .map((s) => s.id),
        ]
      : [id];
    if (shown.some((s) => this.working(s))) return 'working';
    return shown.some((s) => this.state.replying().has(s)) ? 'replying' : null;
  }

  /** The buttons of row `index` (in the order shown): title, pin, export, delete. */
  private rowButtons(index: number): HTMLElement[] {
    const row = this.host.nativeElement.querySelectorAll<HTMLElement>('.list li.item')[index];
    return row ? [...row.querySelectorAll<HTMLElement>('button:not(.thread-fold)')] : [];
  }

  /** Focuses button `col` of row `index` (clamped to the list). */
  focusRow(index: number, col = 0): void {
    const list = this.ordered();
    if (!list.length) return;
    const i = Math.max(0, Math.min(list.length - 1, index));
    this.focusedId.set(list[i].id);
    if (this.reveal(i)) {
      afterNextRender(() => this.rowButtons(i)[col]?.focus(), { injector: this.injector });
      return;
    }
    this.rowButtons(i)[col]?.focus();
  }

  /**
   * Keyboard in the list: ↑/↓/Home/End between conversations (across the sections), →/← between
   * a row's buttons (title, open beside, pin, export, delete), O opens it beside, P pins/unpins, Delete asks to remove it.
   * F2 (rename) is handled on the title.
   */
  onRowKey(e: KeyboardEvent, session: Session, col: number): void {
    const last = this.ordered().length - 1;
    const index = this.ordered().indexOf(session);
    const moves: Record<string, () => void> = {
      ArrowDown: () => this.focusRow(index + 1),
      ArrowUp: () => this.focusRow(index - 1),
      Home: () => this.focusRow(0),
      End: () => this.focusRow(last),
      ArrowRight: () => this.focusRow(index, Math.min(col + 1, this.rowButtons(index).length - 1)),
      ArrowLeft: () => this.focusRow(index, Math.max(col - 1, 0)),
      Delete: () => this.askRemove(session),
      o: () => this.openBeside(session),
      O: () => this.openBeside(session),
      p: () => void this.togglePin(session),
      P: () => void this.togglePin(session),
    };
    // As in a tree: ← on a title folds the threads or goes to their conversation, → unfolds.
    if (col === 0 && e.key === 'ArrowLeft') {
      const parent = this.ordered().findIndex((s) => s.id === session.parentId);
      if (this.threadCount(session.id) && !this.isFolded(session.id))
        moves['ArrowLeft'] = () => this.fold(session.id, true);
      else if (parent >= 0) moves['ArrowLeft'] = () => this.focusRow(parent);
    }
    if (col === 0 && e.key === 'ArrowRight' && this.isFolded(session.id))
      moves['ArrowRight'] = () => this.fold(session.id, false);
    const move = moves[e.key];
    if (!move) return;
    e.preventDefault();
    move();
  }

  /** Pins the session to the top of the list or back into its date section; focus stays on its row. */
  async togglePin(session: Session): Promise<void> {
    const on = session.pinnedAt == null;
    const keepFocus = this.host.nativeElement.contains(document.activeElement);
    const at = await this.tauri.setSessionPinned(session.id, on);
    this.model.patch(session.id, { pinnedAt: on ? at : undefined });
    if (keepFocus) this.refocus(session.id);
  }

  private readonly contextMenu = inject(ContextMenuService);

  /** Right click (or the menu key) on a row: everything the row can do, in words. */
  onRowMenu(event: MouseEvent, s: Session): void {
    this.focusedId.set(s.id);
    const pinned = s.pinnedAt != null;
    const project = s.projectDir;
    this.contextMenu.openAt(event, [
      {
        label: t('menu.open'),
        icon: MENU_ICONS.open,
        hint: 'Enter',
        run: () => this.selection(s.id),
      },
      {
        label: t('menu.open-beside'),
        icon: MENU_ICONS.beside,
        hint: 'O',
        disabled: this.isOpen(s.id),
        run: () => this.openBeside(s),
      },
      null,
      {
        label: t('menu.rename'),
        icon: MENU_ICONS.edit,
        hint: 'F2',
        run: () => this.startRename(s),
      },
      {
        label: t(pinned ? 'menu.unpin' : 'menu.pin'),
        icon: MENU_ICONS.pin,
        hint: 'P',
        run: () => this.togglePin(s),
      },
      {
        label: t('menu.export'),
        icon: MENU_ICONS.save,
        run: () => this.exportSession(s),
      },
      ...(project
        ? [
            {
              label: t('menu.project-folder'),
              icon: MENU_ICONS.folder,
              run: () =>
                this.tauri.openFolder(project).catch((e) => this.exportNotice.set(String(e))),
            },
          ]
        : []),
      null,
      {
        label: t('menu.delete'),
        icon: MENU_ICONS.remove,
        hint: 'Delete',
        danger: true,
        run: () => this.askRemove(s),
      },
    ]);
  }

  onRowFocus(id: string): void {
    this.focusedId.set(id);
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

  /** `fromKeyboard` (Enter): focus goes back to the row; a blur leaves focus where the user put it. */
  async finishRename(session: Session, value: string, fromKeyboard = false): Promise<void> {
    if (this.editingId() !== session.id) return;
    this.editingId.set(null);
    if (fromKeyboard) this.refocus(session.id);
    const title = value.trim();
    if (!title || title === session.title) return;
    await this.tauri.renameSession(session.id, title);
    this.model.rename(session.id, title);
  }

  cancelRename(): void {
    const id = this.editingId();
    this.editingId.set(null);
    if (id) this.refocus(id);
  }

  /** Focus the row's title once the rename field is gone. */
  private refocus(id: string): void {
    setTimeout(() => this.focusRow(this.ordered().findIndex((s) => s.id === id)));
  }

  private readonly destroyRef = inject(DestroyRef);

  async ngOnInit(): Promise<void> {
    void this.tauri
      .onSessionTitle((p) => this.model.rename(p.sessionId, p.title))
      .then((unlisten) => this.destroyRef.onDestroy(unlisten))
      .catch(() => {
        // no backend (tests without the event) — titles stay as they are
      });
    await this.reloadList();
    const current = this.state.sessionId();
    if (current) this.model.select(current);
  }

  /** The list could not be read: what is shown stays, with „Spróbuj ponownie”. */
  readonly listFailed = signal<string | null>(null);

  async reloadList(): Promise<void> {
    try {
      this.model.set(await this.tauri.listSessions());
      this.listFailed.set(null);
    } catch (e) {
      this.listFailed.set(String(e));
    }
  }

  readonly folderName = folderName;
  /** Sessions made with "Rozgałęź" (`fork_session` marks them `forked`). */
  isBranch(s: Session): boolean {
    return s.forked === true;
  }

  async selection(id: string): Promise<void> {
    this.model.select(id);
    const session = this.model.list().find((s) => s.id === id);
    // The session works with its own project, model and modes.
    if (session) this.state.openSession(session);
    else this.state.setSessionId(id);
  }

  /** A row dragged onto the chat window opens there (half or quarter of it — `WorkspaceComponent`). */
  onDragStart(event: DragEvent, session: Session): void {
    event.dataTransfer?.setData('text/plain', session.title);
    if (event.dataTransfer) event.dataTransfer.effectAllowed = 'copy';
    this.state.draggedSession.set(session.id);
  }

  /** A subtask session still working (`agent/subtask`). */
  working(id: string): boolean {
    return isWorking(this.state.subtasks()[id]);
  }

  /** Sessions shown in a chat pane now (all panes, or the single chat). */
  private readonly openIds = computed(() => {
    const panes = this.state.panes();
    return new Set(
      (panes.length ? panes.map((p) => p.sessionId()) : [this.state.sessionId()]).filter(Boolean),
    );
  });

  isOpen(id: string): boolean {
    return this.openIds().has(id);
  }

  /** Opens the session in a pane next to the focused one (split view). */
  openBeside(session: Session): void {
    this.model.select(session.id);
    this.state.openBeside(session);
  }

  async create(): Promise<void> {
    let s = await this.tauri.createSession(t('chat.empty-title'));
    // A new session starts without the folders of the chat on screen.
    const mcpOff = this.state.sessionMcpOff();
    if (mcpOff.length) {
      await this.tauri.setSessionMcpOff(s.id, mcpOff);
      s = { ...s, mcpOff };
    }
    // SessionModel.set re-sorts, so plain concatenation is enough.
    this.model.set([...this.model.list(), s]);
    this.model.select(s.id);
    this.state.sessionAgent.set(null);
    this.state.sessionAssistant.set(null);
    this.state.sessionReadOnly.set(false);
    this.state.sessionAutonomous.set(false);
    this.state.sessionInProject.set(false);
    this.state.sessionLeanTools.set(false);
    this.state.sessionKnowledge.set([]);
    this.state.setFolders([]);
    this.state.setSessionId(s.id);
  }

  async exportSession(session: Session): Promise<void> {
    try {
      const path = await this.tauri.exportSession(session.id);
      this.exportNotice.set(t('mcp.exported', { path }));
    } catch (e) {
      this.exportNotice.set(t('sessions.export-failed', { error: String(e) }));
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
    if (!session) return;
    const index = this.ordered().findIndex((s) => s.id === session.id);
    await this.remove(session.id);
    // The row is gone: keyboard focus goes to the one that took its place.
    setTimeout(() => this.focusRow(index));
  }

  async remove(id: string): Promise<void> {
    // Its subtasks go with it (the backend returns every id removed).
    const removed = await this.tauri.deleteSession(id);
    for (const sid of removed) {
      this.model.remove(sid);
      // Every pane showing it (not only the focused one) is left empty.
      this.state.forgetSession(sid);
    }
  }

  deleteMessage(session: Session): string {
    const subtasks = this.model.list().filter((s) => s.parentId === session.id).length;
    return subtasks
      ? t('sessions.delete-message-subtasks', { title: session.title, count: subtasks })
      : t('sessions.delete-message', { title: session.title });
  }

  /** Krótki format daty zgodny z makietą, np. "29 lis, 09:12". */
  fmt(ts: number): string {
    return new Date(ts).toLocaleString(currentLanguage(), {
      day: 'numeric',
      month: 'short',
      hour: '2-digit',
      minute: '2-digit',
    });
  }
}
