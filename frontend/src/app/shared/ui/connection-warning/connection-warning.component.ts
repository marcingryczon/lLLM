import { Component, input, output } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/** "Brak połączenia z modelem" card from the `Empty v2` mockup. */
@Component({
  selector: 'app-connection-warning',
  imports: [TranslatePipe],
  template: `
    <div class="card" role="alert">
      <strong class="title">{{ 'conn-warning.title' | t }}</strong>
      <p class="msg">{{ message() }}</p>
      <div class="actions">
        <button type="button" class="btn-primary" (click)="openSettings.emit()">
          {{ 'conn-warning.open-settings' | t }}
        </button>
        <button type="button" class="btn-ghost" [disabled]="checking()" (click)="recheck.emit()">
          {{ (checking() ? 'conn-warning.checking' : 'conn-warning.recheck') | t }}
        </button>
      </div>
    </div>
  `,
  styles: `
    :host {
      display: block;
      width: min(480px, 100%);
    }
    .card {
      padding: 14px 16px;
      text-align: left;
      border: 1px solid var(--warning-border);
      background: var(--warning-soft);
      border-radius: var(--radius);
    }
    .title {
      color: var(--warning);
      font-size: 13px;
    }
    .msg {
      margin: 6px 0 12px;
      line-height: 1.45;
      color: var(--text-secondary);
    }
    .actions {
      display: flex;
      gap: 8px;
    }
  `,
})
export class ConnectionWarningComponent {
  readonly message = input.required<string>();
  readonly checking = input(false);
  readonly openSettings = output<void>();
  readonly recheck = output<void>();
}
