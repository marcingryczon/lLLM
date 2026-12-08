import { Component, computed, inject, OnInit, output, signal } from '@angular/core';
import { ConnectionProfile } from '../../core/types';
import { profileSettings, serverLabel } from '../../core/profile';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import { ModelPanelModel } from './model-panel.model';
import { TranslatePipe } from '../../core/i18n/translate.pipe';

/** `ModelPanel` mockup: the TabbyAPI model on the server, opened from the model chip. */
@Component({
  selector: 'app-model-panel',
  imports: [TranslatePipe],
  template: `
    <div class="panel" role="dialog" [attr.aria-label]="'model-panel.title' | t">
      @if (profiles().length) {
        <span class="label">{{ 'model-panel.profiles' | t }}</span>
        <ul class="list conn-list">
          @for (p of profiles(); track p.name) {
            <li>
              <button
                type="button"
                class="conn"
                [class.active]="isActive(p)"
                [attr.aria-current]="isActive(p) ? true : null"
                [disabled]="switching()"
                (click)="switchTo(p)"
              >
                <span class="conn-text">
                  <span class="conn-name">{{ p.name }}</span>
                  <span class="conn-meta">{{ server(p.apiBase) }} · {{ p.model }}</span>
                </span>
                @if (isActive(p)) {
                  <span class="conn-state">{{ 'model-panel.active' | t }}</span>
                }
              </button>
            </li>
          }
        </ul>
        <hr class="divider" />
      }
      <h2 class="title">{{ 'model-panel.title' | t }}</h2>
      @if (panel.models(); as m) {
        <div class="loaded">
          <span class="dot" [class.on]="!!m.loaded" aria-hidden="true"></span>
          <span class="name">{{ m.loaded ?? ('model-panel.nothing-loaded' | t) }}</span>
          @if (m.loaded) {
            <button
              type="button"
              class="link-btn danger"
              [disabled]="panel.busy() !== null"
              (click)="panel.unload()"
            >
              {{ 'model-panel.unload' | t }}
            </button>
          }
        </div>
        <span class="label">{{ 'model-panel.available' | t }}</span>
        <ul class="list">
          @for (name of m.available; track name) {
            <li>
              <span class="name">{{ name }}</span>
              @if (name === m.loaded) {
                <span class="muted">{{ 'model-panel.loaded' | t }}</span>
              } @else {
                <button
                  type="button"
                  class="link-btn"
                  [disabled]="panel.busy() !== null"
                  [attr.aria-label]="'model-panel.load-name' | t: { name }"
                  (click)="load(name)"
                >
                  {{ 'model-panel.load' | t }}
                </button>
              }
            </li>
          }
        </ul>
      }
      @if (panel.busy(); as busy) {
        <p class="status" role="status">{{ 'model-panel.loading' | t: { name: busy } }}</p>
      } @else if (panel.busy() === '') {
        <p class="status" role="status">{{ 'model-panel.unloading' | t }}</p>
      }
      @if (panel.error(); as err) {
        <p class="status error" role="alert">{{ err }}</p>
      }
      <button type="button" class="link-btn settings-link" (click)="openSettings()">
        {{ 'model-panel.settings' | t }}
      </button>
    </div>
  `,
  styles: `
    .panel {
      width: 380px;
      display: flex;
      flex-direction: column;
      gap: 10px;
      padding: 16px;
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      box-shadow: var(--shadow);
    }
    .title {
      margin: 0;
      font-size: 14px;
      font-weight: 600;
    }
    .loaded,
    .list li {
      display: flex;
      align-items: center;
      gap: 8px;
    }
    .loaded {
      padding: 8px 10px;
      border-radius: 8px;
      background: var(--bg-raised);
    }
    .name {
      flex: 1;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      font: 12.5px var(--font-code);
    }
    .dot {
      width: 8px;
      height: 8px;
      border-radius: 50%;
      background: var(--text-muted);
      &.on {
        background: var(--ok);
      }
    }
    .label {
      font-size: 11px;
      font-weight: 600;
      color: var(--text-muted);
    }
    .list {
      margin: 0;
      padding: 0;
      list-style: none;
      display: flex;
      flex-direction: column;
      gap: 4px;
      max-height: 220px;
      overflow-y: auto;
    }
    .list li {
      padding: 5px 10px;
      color: var(--text-secondary);
    }
    .muted {
      font-size: 12px;
      color: var(--text-muted);
    }
    .link-btn {
      text-decoration: none;
      font-size: 12px;
    }
    .danger {
      color: var(--danger);
    }
    .status {
      margin: 0;
      font-size: 12px;
      color: var(--text-secondary);
      &.error {
        color: var(--danger);
      }
    }
    .divider {
      width: 100%;
      margin: 2px 0;
      border: 0;
      border-top: 1px solid var(--border);
    }
    .conn-list {
      max-height: 180px;
    }
    .conn-list li {
      padding: 0;
    }
    .conn {
      display: flex;
      align-items: center;
      gap: 8px;
      width: 100%;
      padding: 6px 10px;
      border: 0;
      border-radius: 6px;
      background: none;
      color: inherit;
      font: inherit;
      text-align: left;
      cursor: pointer;
      &:hover:not(:disabled) {
        background: var(--bg-raised);
      }
      &.active {
        background: var(--accent-soft);
      }
      &:focus-visible {
        outline-offset: -2px;
      }
    }
    .conn-text {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-width: 0;
    }
    .conn-name {
      font-size: 12.5px;
      color: var(--text-primary);
    }
    .active .conn-name {
      font-weight: 600;
    }
    .conn-meta {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      font: 11px var(--font-code);
      color: var(--text-muted);
    }
    .conn-state {
      font-size: 11px;
      color: var(--accent);
    }
    .settings-link {
      align-self: flex-start;
    }
  `,
})
export class ModelPanelComponent implements OnInit {
  private readonly tauri = inject(TauriService);
  private readonly state = inject(AppState);
  readonly panel = new ModelPanelModel(this.tauri);
  /** A model was loaded or a profile switched (the parent closes the panel). */
  readonly changed = output<string>();
  /** The Ustawienia window was opened from the panel. */
  readonly closed = output<void>();
  readonly profiles = computed(() => this.state.settings()?.profiles ?? []);
  readonly switching = signal(false);
  readonly server = serverLabel;

  ngOnInit(): void {
    void this.panel.refresh();
  }

  isActive(p: ConnectionProfile): boolean {
    const s = this.state.settings();
    return !!s && s.apiBase === p.apiBase && this.state.model() === p.model;
  }

  /** Loads the model and makes it the one the chat uses. */
  async load(name: string): Promise<void> {
    if (!(await this.panel.load(name))) return;
    this.state.setModel(name);
    await this.tauri.saveSettings({ model: name }).catch(() => undefined);
    this.changed.emit(name);
  }

  /** A saved connection: its server, key and model are saved and used at once. */
  async switchTo(p: ConnectionProfile): Promise<void> {
    this.switching.set(true);
    try {
      const saved = await this.tauri.saveSettings(profileSettings(p));
      this.state.setSettings({ ...this.state.settings(), ...saved });
      this.state.setModel(p.model);
      this.panel.error.set(null);
      this.changed.emit(p.model);
    } catch (e) {
      this.panel.error.set(String(e));
    } finally {
      this.switching.set(false);
    }
  }

  openSettings(): void {
    this.state.openSettings('connection');
    this.closed.emit();
  }
}
