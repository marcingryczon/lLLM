import { Component, computed, effect, inject, OnInit } from '@angular/core';
import { CommonModule } from '@angular/common';
import { AppState } from '../../core/app-state';
import { SettingsModel } from './settings.model';

const THEMES = ['dark', 'light', 'system'] as const;
const THEME_LABELS: Record<string, string> = { dark: 'Ciemny', light: 'Jasny', system: 'System' };

@Component({
  selector: 'app-settings',
  imports: [CommonModule],
  templateUrl: './settings.component.html',
  styleUrl: './settings.component.scss',
})
export class SettingsComponent implements OnInit {
  readonly settings = inject(SettingsModel);
  private readonly state = inject(AppState);
  readonly themes = THEMES;
  readonly themeLabels = THEME_LABELS;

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
  }

  ngOnInit(): void {
    this.settings.load().catch(() => {});
    this.settings.refreshModels().catch(() => {});
  }
}