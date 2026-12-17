import { Component, computed, ElementRef, input, output, signal, viewChild } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/** From this share of the context the percentage is written next to the ring. */
const WARN_AT = 80;

/**
 * Context used by the chat: a small ring under the composer (the percentage appears only when room
 * runs out) and a panel with the exact numbers and "Kompaktuj rozmowę".
 */
@Component({
  selector: 'app-context-meter',
  imports: [TranslatePipe],
  host: { class: 'pop-host', '(keydown.escape)': 'close($event)' },
  template: `
    <button
      #chip
      type="button"
      class="web-chip ctx-chip"
      [class.warn]="warn()"
      [class.busy]="compacting()"
      aria-haspopup="dialog"
      [attr.aria-expanded]="open()"
      [attr.aria-label]="'chat.ctx-tip' | t: { used: exact() }"
      [title]="'chat.ctx-tip' | t: { used: exact() }"
      (click)="open.set(!open())"
    >
      @if (percent() !== null || !short()) {
        <svg class="ctx-ring" viewBox="0 0 16 16" width="15" height="15" aria-hidden="true">
          <circle class="ctx-ring-track" cx="8" cy="8" r="6" />
          @if (percent(); as p) {
            <circle
              class="ctx-ring-fill"
              cx="8"
              cy="8"
              r="6"
              pathLength="100"
              [attr.stroke-dasharray]="p + ' 100'"
            />
          }
        </svg>
      }
      @if (percent() === null) {
        <span>{{ short() }}</span>
      } @else if (warn()) {
        <span>{{ percent() }}%</span>
      }
    </button>
    @if (open()) {
      <div class="pop-backdrop" (click)="open.set(false)"></div>
      <div
        class="pop-panel pop-end pop-small"
        role="dialog"
        [attr.aria-label]="'chat.ctx-label' | t"
      >
        <div class="pop-head" aria-hidden="true">{{ 'chat.ctx-label' | t }}</div>
        <p class="pop-note">{{ exact() }}</p>
        <p class="pop-note">{{ 'chat.compact-tip' | t }}</p>
        <button
          type="button"
          class="btn-ghost ctx-compact"
          [disabled]="!canCompact() || compacting()"
          (click)="leave(); compact.emit()"
        >
          {{ (compacting() ? 'chat.compacting' : 'chat.compact') | t }}
        </button>
      </div>
    }
  `,
})
export class ContextMeterComponent {
  /** Share of the context used; `null` = the limit is not known. */
  readonly percent = input<number | null>(null);
  /** "48k / 229k"; empty = no numbers yet. */
  readonly short = input('');
  /** "48 213 z 229 376 tokenów (21%)". */
  readonly exact = input('');
  readonly canCompact = input(false);
  readonly compacting = input(false);
  readonly compact = output<void>();

  readonly open = signal(false);
  readonly warn = computed(() => (this.percent() ?? 0) >= WARN_AT);

  private readonly chip = viewChild.required<ElementRef<HTMLButtonElement>>('chip');

  leave(): void {
    this.open.set(false);
    this.chip().nativeElement.focus();
  }

  /** Esc closes the panel only (not the reply in the chat). */
  close(event: Event): void {
    if (!this.open()) return;
    event.stopPropagation();
    this.leave();
  }
}
