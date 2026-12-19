import {
  afterNextRender,
  Component,
  computed,
  inject,
  OnInit,
  signal,
  effect,
  untracked,
} from '@angular/core';
import { Router, RouterOutlet } from '@angular/router';
import { currentLanguage, I18nService, t } from './core/i18n/i18n';
import { TranslatePipe } from './core/i18n/translate.pipe';
import { TauriService } from './core/tauri.service';
import { ThemeService, Theme } from './core/theme.service';
import { AppState, createRootState, SIDEBAR_MAX, SIDEBAR_MIN } from './core/app-state';
import { ConnectionModel } from './core/connection.model';
import { UpdateModel } from './core/update.model';
import { SessionsComponent } from './features/sessions/sessions.component';
import { SettingsModel } from './features/settings/settings.model';
import { ErrorBannerComponent } from './shared/ui/error-banner/error-banner.component';
import { ModelPanelComponent } from './features/model-panel/model-panel.component';
import { WhatsNewDialogComponent } from './shared/ui/whats-new-dialog/whats-new-dialog.component';
import { ContextMenuComponent } from './shared/ui/context-menu/context-menu.component';
import { ContextMenuService, MENU_ICONS } from './core/context-menu';
import { copyText } from './core/clipboard';
import { SearchPaletteComponent } from './features/search/search-palette.component';
import { SettingsComponent } from './features/settings/settings.component';
import { MarkdownService } from './core/markdown.service';
import type { LegacyData, ReleaseNotes } from './core/types';
import { ConfirmDialogComponent } from './shared/ui/confirm-dialog/confirm-dialog.component';

/** Lucide "settings" icon of the title bar button that opens the Ustawienia window. */
const GEAR_ICON =
  'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z';

@Component({
  selector: 'app-root',
  imports: [
    RouterOutlet,
    SessionsComponent,
    ErrorBannerComponent,
    ModelPanelComponent,
    WhatsNewDialogComponent,
    SearchPaletteComponent,
    ContextMenuComponent,
    SettingsComponent,
    ConfirmDialogComponent,
    TranslatePipe,
  ],
  templateUrl: './app.html',
  styleUrl: './app.scss',
  host: {
    '(document:keydown)': 'onShortcut($event)',
    '(document:contextmenu)': 'contextMenu.openAt($event)',
  },
  providers: [
    { provide: AppState, useFactory: createRootState },
    {
      provide: SettingsModel,
      useFactory: (tauri: TauriService, theme: ThemeService) => new SettingsModel(tauri, theme),
      deps: [TauriService, ThemeService],
    },
  ],
})
export class App implements OnInit {
  readonly gearIcon = GEAR_ICON;
  /** The right-click menu: components open it with their actions, the rest of the app lands here. */
  readonly contextMenu = inject(ContextMenuService);
  /** Problem reported by the backend at start (e.g. recovered database). */
  readonly startupNotice = signal<string | null>(null);
  /** Data an older build left in `target`, offered for import (development builds only). */
  readonly legacy = signal<LegacyData | null>(null);
  /** "Co nowego" after the updater installed this version (shown once). */
  readonly whatsNew = signal<{ version: string; html: string | null } | null>(null);
  /** "Model na serwerze" panel under the model chip. */
  readonly modelPanel = signal(false);
  readonly connectionLabel = computed(() => {
    switch (this.connection.state()) {
      case 'checking':
        return t('app.conn-checking');
      case 'ok':
        return t('app.conn-ok');
      case 'warn':
        return this.connection.modelIssue()?.label ?? '';
      case 'error':
        return t('app.conn-error');
      default:
        return '';
    }
  });

  /** Saved API address + key last seen (a change = check the connection again). */
  private endpoint: string | null = null;

  constructor(
    readonly state: AppState,
    readonly connection: ConnectionModel,
    readonly update: UpdateModel,
    private readonly tauri: TauriService,
    private readonly theme: ThemeService,
    private readonly router: Router,
    private readonly markdown: MarkdownService,
    private readonly i18n: I18nService,
  ) {
    // The window starts hidden and is shown once the first frame is drawn (no white flash).
    afterNextRender(() => {
      this.tauri.windowReady().catch(() => {});
    });
    // The interface language saved in Ustawienia → Interfejs ("system" until the settings load).
    effect(() => {
      const lang = this.state.settings()?.language;
      if (lang) untracked(() => void this.i18n.use(lang));
    });
    // Retrying a lost connection: timing from the settings (Ustawienia → Połączenie).
    effect(() => {
      const s = this.state.settings();
      if (s) this.connection.setRetry(s.reconnectIntervalMs ?? 5000, s.reconnectMaxS ?? 300);
    });
    // The last chosen model is checked once the connection is known, and again on every change —
    // only against a fresh check of the saved server (after a profile switch the old server's
    // status must not "fix" the new model to the old server's one).
    effect(() => {
      const model = this.state.model();
      if (this.connection.savedReady()) untracked(() => void this.checkModel(model));
    });
    // Another server or key was saved (a connection profile): check the new endpoint at once.
    effect(() => {
      const s = this.state.settings();
      if (!s) return;
      const endpoint = `${s.apiBase}\n${s.apiKey}`;
      if (this.endpoint !== null && endpoint !== this.endpoint)
        untracked(() => void this.connection.check());
      this.endpoint = endpoint;
    });
  }

  /** A model was loaded from the panel (may be the same name — check it again anyway). */
  onModelLoaded(): void {
    this.modelPanel.set(false);
    void this.checkModel(this.state.model());
  }

  /** Verifies the chat's model; a name the server does not know is replaced by the server's model. */
  private async checkModel(model: string): Promise<void> {
    let replacement = await this.connection.verifyModel(model);
    if (!replacement || replacement === model) return;
    // Replace only on a fresh answer of the saved server: right after a profile switch the
    // status may still be the old server's, whose model must not overwrite the new one.
    await this.connection.check();
    replacement = await this.connection.verifyModel(this.state.model());
    if (!replacement || replacement === this.state.model()) return;
    this.state.setModel(replacement);
    try {
      this.state.setSettings(await this.tauri.saveSettings({ model: replacement }));
    } catch {
      // The chat already uses the server's model; saving it again happens on the next change.
    }
  }

  /** Text of the import question: where the data is and what it holds. */
  legacyMessage(found: LegacyData): string {
    return t('app.legacy-message', {
      path: found.path,
      count: found.sessions,
      messages: found.messages,
      memories: found.memories,
    });
  }

  /** „Importuj”: the backend copies the data on the next start (restarting now when it can). */
  async importLegacy(found: LegacyData): Promise<void> {
    this.legacy.set(null);
    try {
      const restarting = await this.tauri.importLegacyData(found.path);
      if (!restarting) this.startupNotice.set(t('app.legacy-restart'));
    } catch (e) {
      this.startupNotice.set(String(e));
    }
  }

  private showReleaseNotes(n: ReleaseNotes | null): void {
    if (!n) return;
    const notes = n.notes.trim();
    this.whatsNew.set({ version: n.version, html: notes ? this.markdown.render(notes) : null });
  }

  /** Right click on the model chip in the title bar. */
  onModelMenu(event: MouseEvent): void {
    const model = this.state.model();
    this.contextMenu.openAt(event, [
      { label: t('menu.copy-model'), icon: MENU_ICONS.copy, run: () => copyText(model) },
      {
        label: t('menu.check-connection'),
        icon: MENU_ICONS.retry,
        run: () => this.connection.check(),
      },
      {
        label: t('menu.connection'),
        icon: MENU_ICONS.settings,
        run: () => this.state.openSettings('connection'),
      },
    ]);
  }

  /** The "Aktualizacja x.y.z" chip opens Ustawienia → Aktualizacje. */
  openUpdates(): void {
    this.state.openSettings('updates');
  }

  /** Tooltip of the connection status: the model problem first, else the server's message. */
  readonly connectionTitle = computed(() => {
    const base = this.connection.modelIssue()?.detail ?? this.connection.status()?.message ?? '';
    const every = (this.state.settings()?.reconnectIntervalMs ?? 5000) / 1000;
    if (this.connection.retrying())
      return t('app.conn-retrying', { base, seconds: every.toLocaleString(currentLanguage()) });
    if (this.connection.gaveUp()) return t('app.conn-gave-up', { base });
    return base;
  });

  /** An empty chat in the focused pane (Ctrl+N, "Nowa rozmowa" in the tray menu). */
  newChat(): void {
    this.state.closeSettings();
    this.state.resetChat();
    void this.router.navigateByUrl('/chat');
  }

  /** Ctrl+N new chat, Ctrl+, the Ustawienia window, Ctrl+K search sessions (README / empty-state shortcuts). */
  readonly sidebarMin = SIDEBAR_MIN;
  readonly sidebarMax = SIDEBAR_MAX;
  /** Dragging the sessions list edge (mockup v20). */
  readonly resizing = signal(false);
  private resizeFrom = { x: 0, width: 0 };

  startResize(e: PointerEvent): void {
    if (e.button !== 0) return;
    e.preventDefault();
    this.resizeFrom = { x: e.clientX, width: this.state.sidebarWidth() };
    this.resizing.set(true);
    try {
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    } catch {
      // no capture (synthetic event) — moves still reach the handle
    }
  }

  resize(e: PointerEvent): void {
    if (!this.resizing()) return;
    this.state.setSidebarWidth(this.resizeFrom.width + e.clientX - this.resizeFrom.x);
  }

  endResize(e: PointerEvent): void {
    if (!this.resizing()) return;
    this.resize(e);
    this.resizing.set(false);
  }

  /** ← → by 16 px, Home / End = narrowest / widest. */
  onSidebarKey(e: KeyboardEvent): void {
    const w = this.state.sidebarWidth();
    const next =
      e.key === 'ArrowLeft'
        ? w - 16
        : e.key === 'ArrowRight'
          ? w + 16
          : e.key === 'Home'
            ? SIDEBAR_MIN
            : e.key === 'End'
              ? SIDEBAR_MAX
              : null;
    if (next === null) return;
    e.preventDefault();
    this.state.setSidebarWidth(next);
  }

  onShortcut(e: KeyboardEvent): void {
    if (e.key === 'Escape' && this.modelPanel()) {
      this.modelPanel.set(false);
      return;
    }
    // Cmd on macOS, Ctrl elsewhere (both together are not a shortcut of ours).
    if (e.ctrlKey === e.metaKey || e.altKey || e.shiftKey) return;
    switch (e.key.toLowerCase()) {
      case 'n':
        e.preventDefault();
        this.newChat();
        break;
      case ',':
        e.preventDefault();
        this.state.openSettings();
        break;
      case 'k':
        e.preventDefault();
        this.state.openSearch();
        break;
      case 'f':
        // Search in the open conversation; elsewhere the key does nothing special.
        if (this.state.settingsSection()) break;
        e.preventDefault();
        this.state.requestFind();
        break;
    }
  }

  ngOnInit(): void {
    this.theme.init();
    // The quick-ask window (global shortcut / tray) sends its question here as a new chat.
    void this.tauri
      .onQuickAsk((text) => this.state.askQuick(text))
      .catch(() => {
        // brak backendu
      });
    void this.tauri
      .onSubtask((p) => this.state.trackSubtask(p))
      .catch(() => {
        // brak backendu
      });
    void this.tauri
      .onNewChat(() => this.newChat())
      .catch(() => {
        // brak backendu
      });
    void this.tauri
      .startupNotice()
      .then((n) => this.startupNotice.set(n))
      .catch(() => {
        // brak backendu — nic do pokazania
      });
    void this.tauri
      .legacyData()
      .then((found) => this.legacy.set(found))
      .catch(() => {
        // brak backendu — nic do zaimportowania
      });
    void this.tauri
      .releaseNotes()
      .then((n) => this.showReleaseNotes(n))
      .catch(() => {
        // brak backendu
      });
    void this.tauri
      .getSettings()
      .then((s) => {
        this.state.setSettings(s);
        this.connection.setRetry(s.reconnectIntervalMs, s.reconnectMaxS);
        if (s.model) this.state.setModel(s.model);
        if (s.updateCheck && s.updateUrl) void this.update.check({ quiet: true });
        const th = s.theme;
        if (th === 'dark' || th === 'light' || th === 'system') {
          this.theme.set(th);
        }
      })
      .catch(() => {
        // Backend nie odpalony - zostaja wartosci domyslne.
      })
      // Status połączenia ma sens także wtedy, gdy ustawienia się nie wczytały.
      .finally(() => void this.connection.check());
  }
}
