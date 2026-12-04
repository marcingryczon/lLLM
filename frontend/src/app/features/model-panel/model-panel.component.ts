import { Component, inject, OnInit, output, signal } from '@angular/core';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import { ModelPanelModel } from './model-panel.model';

/** `ModelPanel` mockup: the TabbyAPI model on the server, opened from the model chip. */
@Component({
  selector: 'app-model-panel',
  template: `
    <div class="panel" role="dialog" aria-label="Model na serwerze">
      <h2 class="title">Model na serwerze</h2>
      @if (panel.models(); as m) {
        <div class="loaded">
          <span class="dot" [class.on]="!!m.loaded" aria-hidden="true"></span>
          <span class="name">{{ m.loaded ?? 'Nic nie jest załadowane' }}</span>
          @if (m.loaded) {
            <button type="button" class="link-btn danger" [disabled]="panel.busy() !== null" (click)="panel.unload()">Wyładuj</button>
          }
        </div>
        <span class="label">Dostępne na serwerze</span>
        <ul class="list">
          @for (name of m.available; track name) {
            <li>
              <span class="name">{{ name }}</span>
              @if (name === m.loaded) {
                <span class="muted">załadowany</span>
              } @else {
                <button type="button" class="link-btn" [disabled]="panel.busy() !== null"
                        [attr.aria-label]="'Załaduj ' + name" (click)="load(name)">Załaduj</button>
              }
            </li>
          }
        </ul>
      }
      @if (panel.busy(); as busy) {
        <p class="status" role="status">Ładowanie {{ busy }}…</p>
      } @else if (panel.busy() === '') {
        <p class="status" role="status">Wyładowywanie…</p>
      }
      @if (panel.error(); as err) {
        <p class="status error" role="alert">{{ err }}</p>
      }
      <label class="label" for="admin-key">Klucz administratora TabbyAPI (ładowanie modeli)</label>
      <div class="key">
        <input id="admin-key" class="input" type="password" autocomplete="off" [value]="adminKey()"
               (input)="adminKey.set($any($event.target).value)" />
        <button type="button" class="btn-ghost" (click)="saveKey()">Zapisz klucz</button>
      </div>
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
    .title { margin: 0; font-size: 14px; font-weight: 600; }
    .loaded, .list li { display: flex; align-items: center; gap: 8px; }
    .loaded { padding: 8px 10px; border-radius: 8px; background: var(--bg-raised); }
    .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; font: 12.5px var(--font-code); }
    .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text-muted); &.on { background: var(--ok); } }
    .label { font-size: 11px; font-weight: 600; color: var(--text-muted); }
    .list { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 4px; max-height: 220px; overflow-y: auto; }
    .list li { padding: 5px 10px; color: var(--text-secondary); }
    .muted { font-size: 12px; color: var(--text-muted); }
    .link-btn { text-decoration: none; font-size: 12px; }
    .danger { color: var(--danger); }
    .status { margin: 0; font-size: 12px; color: var(--text-secondary); &.error { color: var(--danger); } }
    .key { display: flex; gap: 8px; }
    .input {
      flex: 1;
      height: 32px;
      padding: 0 10px;
      font: inherit;
      color: var(--text-primary);
      background: var(--bg-input, #fff);
      border: 1px solid var(--border);
      border-radius: 8px;
    }
  `,
})
export class ModelPanelComponent implements OnInit {
  private readonly tauri = inject(TauriService);
  private readonly state = inject(AppState);
  readonly panel = new ModelPanelModel(this.tauri);
  readonly adminKey = signal('');
  /** A model was loaded (the parent may close the panel). */
  readonly changed = output<string>();

  ngOnInit(): void {
    this.adminKey.set(this.state.settings()?.adminKey ?? '');
    void this.panel.refresh();
  }

  /** Loads the model and makes it the one the chat uses. */
  async load(name: string): Promise<void> {
    if (!(await this.panel.load(name))) return;
    this.state.setModel(name);
    await this.tauri.saveSettings({ model: name }).catch(() => undefined);
    this.changed.emit(name);
  }

  async saveKey(): Promise<void> {
    try {
      await this.tauri.saveSettings({ adminKey: this.adminKey() });
      this.panel.error.set(null);
    } catch (e) {
      this.panel.error.set(String(e));
    }
  }
}
