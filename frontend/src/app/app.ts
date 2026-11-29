import { Component, computed, OnInit } from '@angular/core';
import { RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { TauriService } from './core/tauri.service';
import { ThemeService, Theme } from './core/theme.service';
import { AppState } from './core/app-state';
import { ConnectionModel } from './core/connection.model';
import { SessionsComponent } from './features/sessions/sessions.component';
import { SettingsModel } from './features/settings/settings.model';

/** Title bar tabs; icons are lucide paths (message-square, settings, plug) as in the mockups. */
const TABS = [
  { path: '/chat', label: 'Czat', icon: 'M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z' },
  {
    path: '/settings',
    label: 'Ustawienia',
    icon: 'M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z',
  },
  { path: '/mcp', label: 'MCP', icon: 'M12 22v-5M9 8V2M15 8V2M18 8v5a6 6 0 0 1-12 0V8z' },
] as const;

@Component({
  selector: 'app-root',
  imports: [RouterLink, RouterLinkActive, RouterOutlet, SessionsComponent],
  templateUrl: './app.html',
  styleUrl: './app.scss',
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
  readonly connectionLabel = computed(() => {
    switch (this.connection.state()) {
      case 'checking':
        return 'sprawdzanie…';
      case 'ok':
        return 'połączono';
      case 'error':
        return 'brak połączenia';
      default:
        return '';
    }
  });

  constructor(
    readonly state: AppState,
    readonly connection: ConnectionModel,
    private readonly tauri: TauriService,
    private readonly theme: ThemeService,
  ) {}

  ngOnInit(): void {
    this.theme.init();
    void this.tauri
      .getSettings()
      .then(s => {
        this.state.setSettings(s);
        if (s.model) this.state.setModel(s.model);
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