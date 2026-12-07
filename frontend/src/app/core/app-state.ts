import { signal } from '@angular/core';
import { AppSettings, Message, Session } from './types';

/** Sections of the Ustawienia window (`SETTINGS_TABS` in the settings feature gives their order). */
export type SettingsSection =
  | 'connection' | 'generation' | 'thinking' | 'agent' | 'permissions' | 'mcp' | 'memory'
  | 'prompts' | 'assistants' | 'interface' | 'stats' | 'data' | 'updates';

const SIDEBAR_KEY = 'lllm.sidebarOpen';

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
  /** The section shown in the Ustawienia window over the app (null = the window is closed). */
  readonly settingsSection = signal<SettingsSection | null>(null);
  /** Bumped after an import (Ustawienia → Dane); the sidebar reads the session list again. */
  readonly sessionsReload = signal(0);
  /** Bumped by Ctrl+F; the chat opens (or focuses) its search bar. */
  readonly findRequest = signal(0);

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
