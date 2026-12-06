import { Component, computed, OnInit, signal, effect, untracked } from '@angular/core';
import { Router, RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { TauriService } from './core/tauri.service';
import { ThemeService, Theme } from './core/theme.service';
import { AppState } from './core/app-state';
import { ConnectionModel } from './core/connection.model';
import { UpdateModel } from './core/update.model';
import { SessionsComponent } from './features/sessions/sessions.component';
import { SettingsModel } from './features/settings/settings.model';
import { ErrorBannerComponent } from './shared/ui/error-banner/error-banner.component';
import { ModelPanelComponent } from './features/model-panel/model-panel.component';
import { WhatsNewDialogComponent } from './shared/ui/whats-new-dialog/whats-new-dialog.component';
import { SearchPaletteComponent } from './features/search/search-palette.component';
import { MarkdownService } from './core/markdown.service';
import type { ReleaseNotes } from './core/types';

/** Title bar tabs; icons are lucide paths (message-square, brain, settings, plug, chart-column) as in the mockups. */
const TABS = [
  { path: '/chat', label: 'Czat', icon: 'M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z' },
  {
    path: '/memory',
    label: 'Pamięć',
    icon: 'M12 5a3 3 0 1 0-6 .1 4 4 0 0 0-2.5 5.8 4 4 0 0 0 .6 6.6A4 4 0 1 0 12 18zM12 5a3 3 0 1 1 6 .1 4 4 0 0 1 2.5 5.8 4 4 0 0 1-.6 6.6A4 4 0 1 1 12 18zM12 5v13',
  },
  { path: '/mcp', label: 'MCP', icon: 'M12 22v-5M9 8V2M15 8V2M18 8v5a6 6 0 0 1-12 0V8z' },
  { path: '/stats', label: 'Statystyki', icon: 'M3 3v16a2 2 0 0 0 2 2h16M18 17V9M13 17V5M8 17v-3' },
  // Ustawienia always last: new views go before it.
  {
    path: '/settings',
    label: 'Ustawienia',
    icon: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z',
  },
] as const;

@Component({
  selector: 'app-root',
  imports: [RouterLink, RouterLinkActive, RouterOutlet, SessionsComponent, ErrorBannerComponent, ModelPanelComponent, WhatsNewDialogComponent, SearchPaletteComponent],
  templateUrl: './app.html',
  styleUrl: './app.scss',
  host: { '(document:keydown)': 'onShortcut($event)' },
  providers: [
    { provide: AppState, useFactory: () => new AppState() },
    {
      provide: SettingsModel,
      useFactory: (tauri: TauriService, theme: ThemeService) =>
        new SettingsModel(tauri, theme),
      deps: [TauriService, ThemeService],
    },
  ],
})
export class App implements OnInit {
  readonly tabs = TABS;
  /** Problem reported by the backend at start (e.g. recovered database). */
  readonly startupNotice = signal<string | null>(null);
  /** "Co nowego" after the updater installed this version (shown once). */
  readonly whatsNew = signal<{ version: string; html: string | null } | null>(null);
  /** "Model na serwerze" panel under the model chip. */
  readonly modelPanel = signal(false);
  readonly connectionLabel = computed(() => {
    switch (this.connection.state()) {
      case 'checking':
        return 'sprawdzanie…';
      case 'ok':
        return 'połączono';
      case 'warn':
        return this.connection.modelIssue()?.label ?? '';
      case 'error':
        return 'brak połączenia';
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
  ) {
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
      if (this.endpoint !== null && endpoint !== this.endpoint) untracked(() => void this.connection.check());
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

  private showReleaseNotes(n: ReleaseNotes | null): void {
    if (!n) return;
    const notes = n.notes.trim();
    this.whatsNew.set({ version: n.version, html: notes ? this.markdown.render(notes) : null });
  }

  /** The "Aktualizacja x.y.z" chip opens Ustawienia → Aktualizacje. */
  openUpdates(): void {
    void this.router.navigate(['/settings'], { queryParams: { tab: 'updates' } });
  }

  /** Tooltip of the connection status: the model problem first, else the server's message. */
  readonly connectionTitle = computed(() => {
    const base = this.connection.modelIssue()?.detail ?? this.connection.status()?.message ?? '';
    const every = (this.state.settings()?.reconnectIntervalMs ?? 5000) / 1000;
    if (this.connection.retrying()) return `${base} · ponawiam co ${every.toLocaleString('pl-PL')} s`;
    if (this.connection.gaveUp()) return `${base} · przestałem ponawiać — sprawdź serwer (Ustawienia → Testuj połączenie)`;
    return base;
  });

  /** Ctrl+N new chat, Ctrl+, settings, Ctrl+K search sessions (README / empty-state shortcuts). */
  onShortcut(e: KeyboardEvent): void {
    if (e.key === 'Escape' && this.modelPanel()) {
      this.modelPanel.set(false);
      return;
    }
    if (!e.ctrlKey || e.altKey || e.shiftKey || e.metaKey) return;
    switch (e.key.toLowerCase()) {
      case 'n':
        e.preventDefault();
        this.state.setSessionId(null);
        this.state.setMessages([]);
        void this.router.navigateByUrl('/chat');
        break;
      case ',':
        e.preventDefault();
        void this.router.navigateByUrl('/settings');
        break;
      case 'k':
        e.preventDefault();
        this.state.openSearch();
        break;
      case 'f':
        // Search in the open conversation; elsewhere the key does nothing special.
        if (!this.router.url.startsWith('/chat')) break;
        e.preventDefault();
        this.state.requestFind();
        break;
    }
  }

  ngOnInit(): void {
    this.theme.init();
    void this.tauri
      .startupNotice()
      .then(n => this.startupNotice.set(n))
      .catch(() => {
        // brak backendu — nic do pokazania
      });
    void this.tauri
      .releaseNotes()
      .then(n => this.showReleaseNotes(n))
      .catch(() => {
        // brak backendu
      });
    void this.tauri
      .getSettings()
      .then(s => {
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