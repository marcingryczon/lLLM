import { InjectionToken, Signal, signal } from '@angular/core';
import { AppSettings, Message, Session } from './types';

/** Sections of the Ustawienia window (`SETTINGS_TABS` in the settings feature gives their order). */
export type SettingsSection =
  | 'connection' | 'generation' | 'thinking' | 'agent' | 'permissions' | 'mcp' | 'memory'
  | 'prompts' | 'assistants' | 'interface' | 'stats' | 'data' | 'updates';

const SIDEBAR_KEY = 'lllm.sidebarOpen';

/** Whether the chat's pane is the focused one (global keys — Esc, Ctrl+F — act only there). */
export const PANE_FOCUSED = new InjectionToken<Signal<boolean>>('PANE_FOCUSED');

/** Chats open side by side at most (mockup v14). */
export const MAX_PANES = 3;
/** Smallest share of the width a pane can be dragged down to. */
export const MIN_PANE = 0.2;

/** State of one chat pane; everything else in `AppState` is shared by all panes. */
const PANE_KEYS = new Set<PropertyKey>([
  'sessionId', 'model', 'messages', 'error', 'project', 'sessionAgent', 'sessionAssistant', 'sessionReadOnly', 'focusMessage',
]);

/** localStorage may be unavailable (private mode, tests) — the UI must still work. */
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
  /** Project folder of the chat on screen (or chosen for the next new chat). */
  readonly project = signal<string | null>(null);
  /** A session's project was changed from the chat; the sidebar updates its row. */
  readonly projectChanged = signal<{ sessionId: string; dir: string | null } | null>(null);
  /** Agent mode chosen for the chat on screen (chip "Agent"); `null` = the default from the settings. */
  readonly sessionAgent = signal<boolean | null>(null);
  /** Assistant of the chat on screen (chip "Asystent"; for a new chat: stored with its first message). */
  readonly sessionAssistant = signal<string | null>(null);
  /** Read-only mode of the chat on screen (chip "Tylko odczyt"; a new chat stores it with its first message). */
  readonly sessionReadOnly = signal(false);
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
  /** Bumped by Ctrl+F; the chat opens (or focuses) its search bar. */
  readonly findRequest = signal(0);

  /** Chats open side by side (the root state's chat fields follow the focused one). */
  readonly panes = signal<AppState[]>([]);
  readonly focusedIndex = signal(0);
  /** Share of the width of each pane (sums to 1). */
  readonly paneSizes = signal<number[]>([1]);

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
    const index = this.panes().findIndex(p => p.sessionId() === sessionId);
    if (index < 0) return false;
    this.focusedIndex.set(index);
    return true;
  }

  /** Opens a session in a new pane next to the focused one (in the focused one when the row is full). */
  openBeside(session: Session): void {
    if (this.focusOpen(session.id)) return;
    const panes = this.panes();
    if (!panes.length || panes.length >= MAX_PANES) {
      this.openSession(session);
      return;
    }
    const pane = this.forPane();
    pane.model.set(this.focusedPane().model());
    const at = this.focusedIndex() + 1;
    this.panes.set([...panes.slice(0, at), pane, ...panes.slice(at)]);
    this.paneSizes.set(Array(panes.length + 1).fill(1 / (panes.length + 1)));
    this.focusedIndex.set(at);
    pane.openSession(session);
  }

  /** Closes a pane (the last one stays); its neighbour gets the focus. */
  closePane(index: number): void {
    const panes = this.panes();
    if (panes.length < 2 || index < 0 || index >= panes.length) return;
    this.panes.set(panes.filter((_, i) => i !== index));
    this.paneSizes.set(Array(panes.length - 1).fill(1 / (panes.length - 1)));
    const focused = this.focusedIndex();
    this.focusedIndex.set(focused > index || (focused === index && index > 0) ? focused - 1 : focused);
  }

  /** Moves the border right of pane `index` by `delta` (share of the width). */
  resizePanes(index: number, delta: number): void {
    const sizes = [...this.paneSizes()];
    if (index < 0 || index + 1 >= sizes.length) return;
    const pair = sizes[index] + sizes[index + 1];
    const left = Math.min(pair - MIN_PANE, Math.max(MIN_PANE, sizes[index] + delta));
    sizes[index] = left;
    sizes[index + 1] = pair - left;
    this.paneSizes.set(sizes);
  }

  /** A deleted session leaves every pane that showed it. */
  forgetSession(sessionId: string): void {
    for (const pane of this.panes().length ? this.panes() : [this]) {
      if (pane.sessionId() === sessionId) {
        pane.setSessionId(null);
        pane.setMessages([]);
      }
    }
  }

  /** Quick-ask window: windows over the chat close, the focused pane starts a new chat with `text`. */
  askQuick(text: string): void {
    const question = text.trim();
    if (!question) return;
    this.closeSettings();
    this.closeSearch();
    this.setSessionId(null);
    this.setMessages([]);
    this.quickAsk.set({ text: question });
  }

  requestFind(): void {
    this.findRequest.update(n => n + 1);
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
    const target = this.panes().find(p => p.sessionId() === session.id);
    if (target && target !== this.focusedPane()) {
      this.focusOpen(session.id);
      target.focusMessage.set(messageId === null ? null : { sessionId: session.id, messageId });
      return;
    }
    this.focusMessage.set(messageId === null ? null : { sessionId: session.id, messageId });
    this.project.set(session.projectDir ?? null);
    if (session.model) this.setModel(session.model);
    this.sessionAgent.set(session.agent ?? null);
    this.sessionAssistant.set(session.assistant ?? null);
    this.sessionReadOnly.set(session.readOnly ?? false);
    this.setSessionId(session.id);
  }

  patchSession(sessionId: string, patch: Partial<Session>): void {
    this.sessionPatch.set({ sessionId, patch });
  }

  addSession(session: Session): void {
    this.newSession.set(session);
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
  shell.panes.set([shell.forPane()]);
  return new Proxy(shell, {
    get(target, key, receiver) {
      if (PANE_KEYS.has(key)) return (target.focusedPane() as unknown as Record<PropertyKey, unknown>)[key];
      return Reflect.get(target, key, receiver);
    },
  });
}

