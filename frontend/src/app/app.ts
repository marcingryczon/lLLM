import { Component, OnInit } from '@angular/core';
import { RouterLink, RouterOutlet } from '@angular/router';
import { TauriService } from './core/tauri.service';
import { ThemeService, Theme } from './core/theme.service';
import { AppState } from './core/app-state';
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
  constructor(
    readonly state: AppState,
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
      });
  }
}