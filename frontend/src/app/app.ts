import { Component, computed, OnInit } from '@angular/core';
import { RouterLink, RouterOutlet } from '@angular/router';
import { TauriService } from './core/tauri.service';
import { ThemeService, Theme } from './core/theme.service';
import { AppState } from './core/app-state';
import { ConnectionModel } from './core/connection.model';
import { SessionsComponent } from './features/sessions/sessions.component';
import { SettingsModel } from './features/settings/settings.model';

@Component({
  selector: 'app-root',
  imports: [RouterLink, RouterOutlet, SessionsComponent],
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
        return this.connection.check();
      })
      .catch(() => {
        // Backend nie odpalony - zostaja wartosci domyslne.
      });
  }
}