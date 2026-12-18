import {
  AfterViewInit,
  Component,
  ElementRef,
  OnDestroy,
  input,
  output,
  viewChild,
} from '@angular/core';
import { focusReturn, trapTab } from '../focus-trap';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/**
 * Confirmation modal from the `Chat v2 · usuń sesję (modal)` mockup. Esc or the backdrop cancels.
 * Focus starts on „Anuluj” (the safe choice), Tab stays in the dialog, and focus goes back to
 * what opened it when it closes.
 */
@Component({
  selector: 'app-confirm-dialog',
  imports: [TranslatePipe],
  host: { '(document:keydown.escape)': 'cancel.emit()' },
  template: `
    <div class="backdrop" (click)="cancel.emit()">
      <div
        #dialog
        class="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="confirm-title"
        (click)="$event.stopPropagation()"
        (keydown)="onKey($event)"
      >
        <div class="head">
          <span class="icon-wrap" aria-hidden="true">
            <svg
              viewBox="0 0 24 24"
              width="18"
              height="18"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
            >
              <path
                d="M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"
              />
            </svg>
          </span>
          <h2 id="confirm-title" class="title">{{ title() }}</h2>
        </div>
        <p class="message">{{ message() }}</p>
        <div class="actions">
          <button #cancelBtn type="button" class="btn-ghost" (click)="cancel.emit()">
            {{ cancelLabel() || ('common.cancel' | t) }}
          </button>
          <button type="button" class="danger" (click)="confirm.emit()">
            {{ confirmLabel() || ('common.confirm' | t) }}
          </button>
        </div>
      </div>
    </div>
  `,
  styles: `
    .backdrop {
      position: fixed;
      inset: 0;
      display: grid;
      place-items: center;
      background: rgba(0, 0, 0, 0.45);
      z-index: 20;
    }
    .dialog {
      width: min(420px, calc(100% - 32px));
      padding: 22px;
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: 12px;
      box-shadow: var(--shadow);
    }
    .head {
      display: flex;
      align-items: center;
      gap: 12px;
    }
    .icon-wrap {
      display: grid;
      place-items: center;
      width: 36px;
      height: 36px;
      border-radius: 50%;
      color: var(--danger);
      background: color-mix(in srgb, var(--danger) 12%, transparent);
    }
    .title {
      margin: 0;
      font-size: 17px;
      font-weight: 600;
    }
    .message {
      margin: 14px 0 18px;
      font-size: 14px;
      line-height: 1.5;
      color: var(--text-secondary);
    }
    .actions {
      display: flex;
      justify-content: flex-end;
      gap: 8px;
    }
    .danger {
      font: inherit;
      font-size: 13px;
      font-weight: 600;
      padding: 8px 14px;
      border-radius: 9px;
      cursor: pointer;
      color: var(--danger);
      background: color-mix(in srgb, var(--danger) 12%, transparent);
      border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent);
    }
  `,
})
export class ConfirmDialogComponent implements AfterViewInit, OnDestroy {
  readonly title = input.required<string>();
  readonly message = input.required<string>();
  /** Empty = „Potwierdź” in the interface language. */
  readonly confirmLabel = input('');
  /** Empty = „Anuluj” in the interface language. */
  readonly cancelLabel = input('');
  readonly confirm = output<void>();
  readonly cancel = output<void>();
  private readonly dialog = viewChild.required<ElementRef<HTMLElement>>('dialog');
  private readonly cancelBtn = viewChild.required<ElementRef<HTMLButtonElement>>('cancelBtn');
  private readonly back = focusReturn();

  ngAfterViewInit(): void {
    this.cancelBtn().nativeElement.focus();
  }

  ngOnDestroy(): void {
    this.back.restore();
  }

  onKey(e: KeyboardEvent): void {
    trapTab(e, this.dialog().nativeElement);
  }
}
