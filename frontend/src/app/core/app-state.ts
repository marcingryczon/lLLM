import { InjectionToken, Signal, computed, signal } from '@angular/core';
import {
  EdgeZone,
  Layout,
  Zone,
  insert,
  layoutLeaves,
  leaf,
  rects,
  remove,
  separators,
  setRatio,
  splitZone,
} from './pane-layout';
import { AppSettings, KnowledgeBase, Message, Session, SubtaskPayload } from './types';
import { forgetDraft } from './drafts';

/** Sections of the Ustawienia window (`SETTINGS_TABS` in the settings feature gives their order). */
export type SettingsSection =
  | 'connection'
  | 'generation'
  | 'thinking'
  | 'agent'
  | 'permissions'
  | 'mcp'
  | 'memory'
  | 'knowledge'
  | 'tasks'
  | 'speech'
  | 'prompts'
  | 'assistants'
  | 'interface'
  | 'stats'
  | 'data'
  | 'updates';

const SIDEBAR_KEY = 'lllm.sidebarOpen';
const SIDEBAR_WIDTH_KEY = 'lllm.sidebarWidth';
/** Sessions list width in px: default and the range it can be dragged to (mockup v20). */
export const SIDEBAR_WIDTH = 300;
export const SIDEBAR_MIN = 220;
export const SIDEBAR_MAX = 520;

const clampSidebar = (px: number) => Math.round(Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, px)));

/** Whether the chat's pane is the focused one (global keys — Esc, Ctrl+F — act only there). */
export const PANE_FOCUSED = new InjectionToken<Signal<boolean>>('PANE_FOCUSED');

/** Chats open side by side at most (mockup v17: halves and quarters of the window). */
export const MAX_PANES = 4;
/** Smallest share of a split a pane can be dragged down to. */
export const MIN_PANE = 0.2;

/** State of one chat pane; everything else in `AppState` is shared by all panes. */
const PANE_KEYS = new Set<PropertyKey>([
  'sessionId',
  'model',
  'messages',
  'error',
  'project',
  'extraDirs',
  'folders',
  'sessionAgent',
  'sessionAssistant',
  'sessionReadOnly',
  'sessionAutonomous',
  'sessionInProject',
  'sessionLeanTools',
  'sessionMcpOff',
  'sessionToolsOff',
  'sessionKnowledge',
  'focusMessage',
]);

/** localStorage may be unavailable (private mode, tests) — the UI must still work. */
function readSidebarWidth(): number {
  try {
    const px = Number(localStorage.getItem(SIDEBAR_WIDTH_KEY));
    return px ? clampSidebar(px) : SIDEBAR_WIDTH;
  } catch {
    return SIDEBAR_WIDTH;
  }
}

const MCP_OFF_KEY = 'lllm.mcpOff';
const TOOLS_OFF_KEY = 'lllm.toolsOff';

/** The last choice of switched-off MCP servers or tool groups: a new chat starts from it. */
function readOff(key: string): string[] {
  try {
    const list: unknown = JSON.parse(localStorage.getItem(key) ?? '[]');
    return Array.isArray(list) ? list.filter((x): x is string => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

function readSidebarOpen(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_KEY) !== 'false';
  } catch {
    return true;
  }
}

/**
 * Globalna, sygnalowa stan aplikacji (wymagane przez zoneless CD —
 * zwykła klasa po `await` nigdy się nie odmaluje).
 */
export class AppState {
  readonly sessionId = signal<string | null>(null);
  readonly model = signal<string>('');
  readonly messages = signal<Message[]>([]);
  readonly error = signal<string | null>(null);
  readonly settings = signal<AppSettings | undefined>(undefined);
  /** Session created outside the sidebar (first message without a session). */
  readonly newSession = signal<Session | null>(null);
  /** Sessions list shown next to the chat (toggled from the title bar, remembered). */
  readonly sidebarOpen = signal(readSidebarOpen());
  /** Width of the sessions list in px (dragged by its edge, remembered). */
  readonly sidebarWidth = signal(readSidebarWidth());
  /** Project folder of the chat on screen (or chosen for the next new chat). */
  readonly project = signal<string | null>(null);
  /** More folders added to the chat (the first one is `project`). */
  readonly extraDirs = signal<string[]>([]);
  /** All folders of the chat, the project first. */
  readonly folders = computed(() => {
    const project = this.project();
    return project ? [project, ...this.extraDirs()] : [];
  });
  /** Agent mode chosen for the chat on screen (chip "Agent"); `null` = the default from the settings. */
  readonly sessionAgent = signal<boolean | null>(null);
  /** Assistant of the chat on screen (chip "Asystent"; for a new chat: stored with its first message). */
  readonly sessionAssistant = signal<string | null>(null);
  /** Read-only mode of the chat on screen (chip "Tylko odczyt"; a new chat stores it with its first message). */
  readonly sessionReadOnly = signal(false);
  /** Autonomous mode of the chat on screen (chip "Tryb autonomiczny", risky; never with read-only). */
  readonly sessionAutonomous = signal(false);
  /** "Autonomiczny w projekcie": work in the chat's folders runs without asking. */
  readonly sessionInProject = signal(false);
  /** "Mniej narzędzi" of the chat on screen (a new chat stores it with its first message). */
  readonly sessionLeanTools = signal(false);
  /**
   * MCP servers switched off for the chat on screen (ids). The tool list of a chat stays what it
   * was chosen to be, so the server's prompt cache is kept; a new chat starts from the last
   * choice and stores it with its first message.
   */
  readonly sessionMcpOff = signal<string[]>(readOff(MCP_OFF_KEY));
  /** Groups of built-in tools switched off for this chat. */
  readonly sessionToolsOff = signal<string[]>(readOff(TOOLS_OFF_KEY));
  /** Knowledge bases the chat on screen uses (ids; a new chat stores them with its first message). */
  readonly sessionKnowledge = signal<string[]>([]);
  /** All knowledge bases (Ustawienia → Wiedza; the mode menu offers them). */
  readonly knowledgeBases = signal<KnowledgeBase[]>([]);
  /** A session changed from the chat (mode, model); the sidebar updates its row. */
  readonly sessionPatch = signal<{ sessionId: string; patch: Partial<Session> } | null>(null);
  /** A search hit opened from the search window: the chat scrolls to that message and marks it (once). */
  readonly focusMessage = signal<{ sessionId: string; messageId: number } | null>(null);
  /** The Ctrl+K search window is open (`App` shows it over every view). */
  readonly searchOpen = signal(false);
  /** A question from the quick-ask window, waiting for the focused chat to send it (`askQuick`). */
  readonly quickAsk = signal<{ text: string } | null>(null);
  /** The section shown in the Ustawienia window over the app (null = the window is closed). */
  readonly settingsSection = signal<SettingsSection | null>(null);
  /** The sessions list as the sidebar has it (titles for the side-by-side panes' headers). */
  readonly sessionList = signal<Session[]>([]);
  /** Bumped after an import (Ustawienia → Dane); the sidebar reads the session list again. */
  readonly sessionsReload = signal(0);
  /** Subtasks seen since start, by their session id (`agent/subtask`; latest progress of each). */
  readonly subtasks = signal<Record<string, SubtaskPayload>>({});
  /** Sessions whose reply is in flight in any pane (the sidebar marks them „odpowiada…”). */
  readonly replying = signal<ReadonlySet<string>>(new Set());
  /** A session dragged from the sidebar (id); the workspace shows where it can be dropped. */
  readonly draggedSession = signal<string | null>(null);
  /** Bumped by Ctrl+F; the chat opens (or focuses) its search bar. */
  readonly findRequest = signal(0);

  /** Chats open side by side (the root state's chat fields follow the focused one), in `layout` order. */
  readonly panes = signal<AppState[]>([]);
  readonly focusedIndex = signal(0);
  /** Where each pane sits: a tree of halves (`pane-layout.ts`); null = a single chat. */
  readonly layout = signal<Layout<AppState> | null>(null);
  readonly paneRects = computed(() => {
    const layout = this.layout();
    return layout ? rects(layout) : new Map<AppState, never>();
  });
  readonly separators = computed(() => {
    const layout = this.layout();
    return layout ? separators(layout) : [];
  });

  /** A new pane's state: own chat fields, the shared ones (settings, windows, workspace) taken from here. */
  forPane(): AppState {
    const pane = new AppState();
    const shared = pane as unknown as Record<PropertyKey, unknown>;
    for (const key of Object.keys(this)) {
      if (!PANE_KEYS.has(key)) shared[key] = (this as unknown as Record<PropertyKey, unknown>)[key];
    }
    return pane;
  }

  /** The focused pane (this state itself when it is not a workspace). */
  focusedPane(): AppState {
    return this.panes()[this.focusedIndex()] ?? this;
  }

  focusPane(index: number): void {
    if (index >= 0 && index < this.panes().length) this.focusedIndex.set(index);
  }

  /** Focuses the pane already showing that session; false = none does. */
  private focusOpen(sessionId: string): boolean {
    const index = this.panes().findIndex((p) => p.sessionId() === sessionId);
    if (index < 0) return false;
    this.focusedIndex.set(index);
    return true;
  }

  /** Puts the panes in `layout`, keeping the focus on `focus` (or the first pane). */
  setLayout(layout: Layout<AppState>, focus: AppState | null = this.focusedPane()): void {
    const panes = layoutLeaves(layout);
    this.layout.set(layout);
    this.panes.set(panes);
    this.focusedIndex.set(Math.max(0, focus ? panes.indexOf(focus) : 0));
  }

  /** Opens a session next to the focused pane (to the right of a wide one, below a narrow one). */
  openBeside(session: Session): void {
    const rect = this.paneRects().get(this.focusedPane());
    this.openAt(session, this.focusedIndex(), rect ? splitZone(rect) : 'right');
  }

  /**
   * A session dropped on pane `index`: an edge splits that pane in half (the session takes the
   * `zone` side), the middle opens it in that pane. A session already open only gets focus;
   * a full window opens it in that pane.
   */
  openAt(session: Session, index: number, zone: Zone): void {
    if (this.focusOpen(session.id)) return;
    const panes = this.panes();
    const target = panes[index];
    if (!target) {
      this.openSession(session);
      return;
    }
    if (zone === 'center' || panes.length >= MAX_PANES) {
      this.focusPane(index);
      this.openSession(session);
      return;
    }
    const pane = this.forPane();
    pane.model.set(target.model());
    this.setLayout(insert(this.layout() ?? leaf(target), target, pane, zone as EdgeZone), pane);
    pane.openSession(session);
  }

  /** Closes a pane (the last one stays); its neighbour takes its place and the focus. */
  closePane(index: number): void {
    const panes = this.panes();
    const pane = panes[index];
    if (panes.length < 2 || !pane) return;
    const focused = this.focusedPane();
    const next = focused !== pane ? focused : panes[index > 0 ? index - 1 : 1];
    this.setLayout(remove(this.layout() ?? leaf(pane), pane), next);
  }

  /** Moves the border of the split at `path` (`separators()`) by `delta` (share of that split). */
  moveSplit(path: string, delta: number): void {
    const split = this.separators().find((s) => s.path === path);
    const layout = this.layout();
    if (split && layout) this.layout.set(setRatio(layout, path, split.ratio + delta, MIN_PANE));
  }

  /** A deleted session leaves every pane that showed it. */
  forgetSession(sessionId: string): void {
    forgetDraft(sessionId);
    for (const pane of this.panes().length ? this.panes() : [this]) {
      if (pane.sessionId() === sessionId) pane.resetChat();
    }
  }

  /** Sets the MCP servers switched off for this chat and remembers them for new chats. */
  setMcpOff(off: string[]): void {
    this.sessionMcpOff.set(off);
    try {
      localStorage.setItem(MCP_OFF_KEY, JSON.stringify(off));
    } catch {
      // the choice then holds only for this chat
    }
  }

  /** The same for the groups of built-in tools. */
  setToolsOff(off: string[]): void {
    this.sessionToolsOff.set(off);
    try {
      localStorage.setItem(TOOLS_OFF_KEY, JSON.stringify(off));
    } catch {
      // the choice then holds only for this chat
    }
  }

  /**
   * An empty new chat. The modes of the one before do not carry over: above all the autonomous
   * mode, which runs everything without asking, has to be confirmed for each conversation.
   */
  resetChat(): void {
    this.sessionAgent.set(null);
    this.sessionAssistant.set(null);
    this.sessionReadOnly.set(false);
    this.sessionAutonomous.set(false);
    this.sessionInProject.set(false);
    this.sessionLeanTools.set(false);
    this.sessionMcpOff.set(readOff(MCP_OFF_KEY));
    this.sessionToolsOff.set(readOff(TOOLS_OFF_KEY));
    this.sessionKnowledge.set([]);
    // The folders of the chat before do not follow into a new one.
    this.setFolders([]);
    this.setSessionId(null);
    this.setMessages([]);
  }

  /** Quick-ask window: windows over the chat close, the focused pane starts a new chat with `text`. */
  askQuick(text: string): void {
    const question = text.trim();
    if (!question) return;
    this.closeSettings();
    this.closeSearch();
    this.resetChat();
    this.quickAsk.set({ text: question });
  }

  /** Records a subtask's progress; true = the sidebar should read the sessions again (new or finished). */
  /** A pane started (`true`) or ended a reply of `sessionId`. */
  setReplying(sessionId: string, on: boolean): void {
    if (this.replying().has(sessionId) === on) return;
    this.replying.update((set) => {
      const next = new Set(set);
      if (on) next.add(sessionId);
      else next.delete(sessionId);
      return next;
    });
  }

  trackSubtask(p: SubtaskPayload): boolean {
    const known = p.childId in this.subtasks();
    this.subtasks.update((all) => ({ ...all, [p.childId]: p }));
    const changed = !known || (p.status !== 'running' && p.status !== 'pending');
    if (changed) this.sessionsReload.update((n) => n + 1);
    return changed;
  }

  requestFind(): void {
    this.findRequest.update((n) => n + 1);
  }

  openSearch(): void {
    this.searchOpen.set(true);
  }

  closeSearch(): void {
    this.searchOpen.set(false);
  }

  /** Opens the Ustawienia window (or switches its section when it is open). */
  openSettings(section: SettingsSection = 'connection'): void {
    this.settingsSection.set(section);
  }

  closeSettings(): void {
    this.settingsSection.set(null);
  }

  /**
   * Opens a session with its own project, model and modes (the sidebar and the search window);
   * `messageId` = scroll to that message and mark it.
   */
  openSession(session: Session, messageId: number | null = null): void {
    const target = this.panes().find((p) => p.sessionId() === session.id);
    if (target && target !== this.focusedPane()) {
      this.focusOpen(session.id);
      target.focusMessage.set(messageId === null ? null : { sessionId: session.id, messageId });
      return;
    }
    this.focusMessage.set(messageId === null ? null : { sessionId: session.id, messageId });
    this.setFolders(sessionFolders(session));
    if (session.model) this.setModel(session.model);
    this.sessionAgent.set(session.agent ?? null);
    this.sessionAssistant.set(session.assistant ?? null);
    this.sessionReadOnly.set(session.readOnly ?? false);
    this.sessionAutonomous.set(session.autonomous ?? false);
    this.sessionInProject.set(session.inProject ?? false);
    this.sessionLeanTools.set(session.leanTools ?? false);
    this.sessionMcpOff.set(session.mcpOff ?? []);
    this.sessionToolsOff.set(session.toolsOff ?? []);
    this.sessionKnowledge.set(session.knowledge ?? []);
    this.setSessionId(session.id);
  }

  setFolders(dirs: string[]): void {
    this.project.set(dirs[0] ?? null);
    this.extraDirs.set(dirs.slice(1));
  }

  patchSession(sessionId: string, patch: Partial<Session>): void {
    this.sessionPatch.set({ sessionId, patch });
  }

  addSession(session: Session): void {
    this.newSession.set(session);
  }

  setSidebarWidth(px: number): void {
    const width = clampSidebar(px);
    this.sidebarWidth.set(width);
    try {
      localStorage.setItem(SIDEBAR_WIDTH_KEY, String(width));
    } catch {
      // not persisted — fine
    }
  }

  resetSidebarWidth(): void {
    this.setSidebarWidth(SIDEBAR_WIDTH);
  }

  toggleSidebar(): void {
    const open = !this.sidebarOpen();
    this.sidebarOpen.set(open);
    try {
      localStorage.setItem(SIDEBAR_KEY, String(open));
    } catch {
      // not persisted — fine
    }
  }

  setSessionId(id: string | null): void {
    this.sessionId.set(id);
  }

  setModel(model: string): void {
    this.model.set(model);
  }

  /** Podmienia całą historię i czyści błąd (zanika przy zmianie sesji). */
  setMessages(messages: Message[]): void {
    this.messages.set([...messages]);
    this.error.set(null);
  }

  setError(message: string | null): void {
    this.error.set(message);
  }

  setSettings(settings: AppSettings): void {
    this.settings.set(settings);
  }
}

/** Folders stored in a session, the project first. */
export function sessionFolders(s: Session): string[] {
  return s.projectDir ? [s.projectDir, ...(s.extraDirs ?? [])] : [];
}

/** The session's fields for these folders (the opposite of `sessionFolders`). */
export function folderFields(dirs: string[]): Pick<Session, 'projectDir' | 'extraDirs'> {
  return { projectDir: dirs[0] ?? null, extraDirs: dirs.slice(1) };
}

/** Last folder name of a path ("D:/Projekty/lLLM" -> "lLLM"). */
export function folderName(path: string): string {
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts.at(-1) ?? path;
}

/**
 * The app's state: chat fields (`sessionId`, `model`, `messages`, modes…) are those of the focused
 * pane, so the title bar, the sessions list, search and settings act on the chat in focus.
 */
export function createRootState(): AppState {
  const shell = new AppState();
  shell.setLayout(leaf(shell.forPane()), null);
  return new Proxy(shell, {
    get(target, key, receiver) {
      if (PANE_KEYS.has(key))
        return (target.focusedPane() as unknown as Record<PropertyKey, unknown>)[key];
      return Reflect.get(target, key, receiver);
    },
  });
}
