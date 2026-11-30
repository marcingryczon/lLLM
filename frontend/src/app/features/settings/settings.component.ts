import { Component, computed, effect, inject, OnInit, signal } from '@angular/core';
import { CommonModule } from '@angular/common';
import { AppState } from '../../core/app-state';
import { ConnectionModel } from '../../core/connection.model';
import { SettingsModel } from './settings.model';

const THEMES = ['dark', 'light', 'system'] as const;

/** OpenAI-compatible endpoints with a known default address (the "Dostawca" row). */
export const PROVIDERS = [
  { label: 'LM Studio', url: 'http://127.0.0.1:1234/v1' },
  { label: 'Ollama', url: 'http://localhost:11434/v1' },
  { label: 'TabbyAPI', url: 'http://localhost:5000/v1' },
  { label: 'OpenAI', url: 'https://api.openai.com/v1' },
] as const;

const sameUrl = (a: string, b: string) =>
  a.trim().replace(/\/+$/, '').toLowerCase() === b.trim().replace(/\/+$/, '').toLowerCase();
const THEME_LABELS: Record<string, string> = { dark: 'Ciemny', light: 'Jasny', system: 'System' };

@Component({
  selector: 'app-settings',
  imports: [CommonModule],
  templateUrl: './settings.component.html',
  styleUrl: './settings.component.scss',
})
export class SettingsComponent implements OnInit {
  readonly settings = inject(SettingsModel);
  readonly connection = inject(ConnectionModel);
  private readonly state = inject(AppState);
  readonly showKey = signal(false);
  readonly themes = THEMES;
  readonly themeLabels = THEME_LABELS;
  readonly providers = PROVIDERS;

  /** Provider matching the address in the form; `null` = "Własny". */
  readonly activeProvider = computed(() => {
    const base = this.settings.form()?.apiBase ?? '';
    return PROVIDERS.find(p => sameUrl(p.url, base))?.label ?? null;
  });

  /** Model list: from the latest backend refresh, otherwise from the form. */
  readonly modelOptions = computed(() => {
    const fromRefresh = this.settings.availableModels();
    if (fromRefresh.length > 0) return fromRefresh;
    return this.settings.form()?.models ?? [];
  });

  constructor() {
    // The model chosen in the form is lifted into the global state
    // (chat sends it with every request).
    effect(() => {
      this.state.setModel(this.settings.form()?.model ?? '');
    });
    // Saved settings become the app's settings (e.g. the chat reads agentEnabled).
    effect(() => {
      const form = this.settings.form();
      if (this.settings.saved() && form) this.state.setSettings(form);
    });
  }

  /** "Własny": keep the address and let the user type their own. */
  focusUrl(): void {
    document.getElementById('api-base')?.focus();
  }

  /** Tests the values currently in the form (also before saving them). */
  async testConnection(): Promise<void> {
    const f = this.settings.form();
    if (!f) return;
    const result = await this.connection.check({ apiBase: f.apiBase, apiKey: f.apiKey });
    if (result.ok && result.models.length > 0) {
      this.settings.availableModels.set(result.models);
    }
  }

  ngOnInit(): void {
    this.settings.load().catch(() => {});
    this.settings.refreshModels().catch(() => {});
  }
}