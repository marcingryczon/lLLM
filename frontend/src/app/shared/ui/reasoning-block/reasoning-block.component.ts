import { Component, computed, input, linkedSignal } from '@angular/core';
import { currentLanguage, t } from '../../../core/i18n/i18n';

/** `ReasoningBlock` from the v2 mockups: the model's reasoning, collapsed once the answer is done. */
@Component({
  selector: 'app-reasoning-block',
  template: `
    <button
      type="button"
      class="reasoning-toggle"
      [attr.aria-expanded]="open()"
      (click)="open.set(!open())"
    >
      <svg
        class="chevron"
        [class.open]="open()"
        viewBox="0 0 24 24"
        width="14"
        height="14"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <path d="m9 18 6-6-6-6" />
      </svg>
      {{ label() }}
    </button>
    @if (open()) {
      <div class="text">{{ text() }}</div>
    }
  `,
  styles: `
    :host {
      display: block;
      margin-bottom: 8px;
    }
    .reasoning-toggle {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 0;
      font: inherit;
      font-size: 12px;
      color: var(--text-muted);
      background: none;
      border: 0;
      cursor: pointer;
    }
    .chevron {
      transition: transform 120ms ease;
    }
    .chevron.open {
      transform: rotate(90deg);
    }
    .text {
      margin-top: 6px;
      padding: 2px 0 2px 14px;
      border-left: 2px solid var(--border);
      color: var(--text-secondary);
      font-size: 13px;
      font-style: italic;
      line-height: 1.5;
      white-space: pre-wrap;
      /* long unbroken runs (number arrays, hashes, URLs) must not widen the chat */
      overflow-wrap: anywhere;
    }
  `,
})
export class ReasoningBlockComponent {
  readonly text = input.required<string>();
  readonly durationMs = input<number | null>(null);
  /** Reasoning still streaming: expanded, no duration yet. */
  readonly live = input(false);

  /** Expanded while live; the user may toggle it at any time. */
  readonly open = linkedSignal(() => this.live());

  readonly label = computed(() => {
    if (this.live()) return t('reasoning.live');
    const ms = this.durationMs();
    if (ms == null) return t('reasoning.done');
    const seconds = (ms / 1000).toLocaleString(currentLanguage(), {
      maximumFractionDigits: 1,
      minimumFractionDigits: 1,
    });
    return t('reasoning.took', { seconds });
  });
}
