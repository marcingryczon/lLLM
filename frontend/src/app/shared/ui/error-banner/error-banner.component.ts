import { Component, input, output } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/** `ErrorBanner` from the v2 mockups: icon, message and an optional "Ponów" action. */
@Component({
  selector: 'app-error-banner',
  imports: [TranslatePipe],
  template: `
    <div class="banner" role="alert">
      <svg
        class="icon"
        viewBox="0 0 24 24"
        width="16"
        height="16"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path
          d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"
        />
        <path d="M12 9v4M12 17h.01" />
      </svg>
      <span class="message">{{ message() }}</span>
      @if (retryable()) {
        <button type="button" class="retry" (click)="retry.emit()">
          {{ retryLabel() ?? ('common.retry' | t) }}
        </button>
      }
      @if (dismissible()) {
        <button type="button" class="retry" (click)="dismiss.emit()">
          {{ 'common.close' | t }}
        </button>
      }
    </div>
  `,
  styles: `
    .banner {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 10px 14px;
      border-radius: var(--radius);
      color: var(--danger);
      background: color-mix(in srgb, var(--danger) 12%, transparent);
      border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent);
      font-size: 13px;
    }
    .icon {
      flex: none;
    }
    .message {
      flex: 1;
      min-width: 0;
      max-height: 10em;
      overflow-y: auto;
      overflow-wrap: anywhere;
    }
    .retry {
      font: inherit;
      font-weight: 600;
      color: inherit;
      background: none;
      border: 0;
      cursor: pointer;
    }
  `,
})
export class ErrorBannerComponent {
  readonly message = input.required<string>();
  /** Show "Ponów"; the parent handles `retry`. */
  readonly retryable = input(false);
  readonly retry = output<void>();
  /** Text of the retry button (default „Ponów”). */
  readonly retryLabel = input<string | null>(null);
  /** Show "Zamknij"; the parent hides the banner on `dismiss`. */
  readonly dismissible = input(false);
  readonly dismiss = output<void>();
}
