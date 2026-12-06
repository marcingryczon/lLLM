import { Component, input, output } from '@angular/core';

/** "Co nowego" after an update (`Dialog · Co nowego` mockup). Esc, the backdrop or OK closes it. */
@Component({
  selector: 'app-whats-new-dialog',
  host: { '(document:keydown.escape)': 'closed.emit()' },
  template: `
    <div class="backdrop" (click)="closed.emit()">
      <div class="dialog" [class.wide]="wide()" role="dialog" aria-modal="true" aria-labelledby="whats-new-title"
           (click)="$event.stopPropagation()">
        <div class="head">
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2"
               stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M12 3l1.9 5.8L20 10.7l-6.1 1.9L12 18.5l-1.9-5.9L4 10.7l6.1-1.9zM5 3v4M3 5h4M19 17v4M17 19h4" />
          </svg>
          <h2 id="whats-new-title" class="title">{{ heading() ?? 'Zaktualizowano do wersji ' + version() }}</h2>
        </div>
        @if (notesHtml()) {
          @if (!heading()) {
            <p class="lead">Co nowego:</p>
          }
          <div class="markdown notes" [innerHTML]="notesHtml()"></div>
        }
        <div class="actions">
          <button type="button" class="btn-primary" (click)="closed.emit()">OK</button>
        </div>
      </div>
    </div>
  `,
  styles: `
    .backdrop { position: fixed; inset: 0; display: grid; place-items: center; background: rgba(0, 0, 0, 0.45); z-index: 20; }
    .dialog {
      width: min(440px, calc(100% - 32px)); max-height: calc(100% - 64px); overflow: auto; padding: 24px;
      background: var(--bg-panel); border: 1px solid var(--border); border-radius: 14px; box-shadow: var(--shadow);
    }
    .head { display: flex; align-items: center; gap: 10px; color: var(--accent); }
    .title { margin: 0; font-size: 16px; font-weight: 600; color: var(--text-primary); }
    .lead { margin: 14px 0 6px; font-size: 13px; color: var(--text-secondary); }
    .notes { font-size: 13px; }
    .notes :is(h3) { margin: 14px 0 4px; font-size: 13px; color: var(--text-primary); }
    .wide { width: min(760px, calc(100% - 32px)); padding: 24px 28px; }
    .wide .notes { font-size: 13.5px; line-height: 1.6; }
    .wide .notes :is(h3) {
      margin: 20px 0 6px; padding-top: 14px; border-top: 1px solid var(--border);
      font-family: var(--font-code); font-size: 14px; color: var(--accent);
    }
    .wide .notes :is(h3):first-child { margin-top: 8px; padding-top: 0; border-top: 0; }
    .actions { display: flex; justify-content: flex-end; margin-top: 16px; }
  `,
})
export class WhatsNewDialogComponent {
  readonly version = input<string>('');
  /** Own title (e.g. the full history from Ustawienia → Aktualizacje) instead of "Zaktualizowano…". */
  readonly heading = input<string | null>(null);
  /** A long text (the whole history): a wider dialog with each version as its own section. */
  readonly wide = input(false);
  /** Release notes as HTML from `MarkdownService` (Angular sanitizes `[innerHTML]` again). */
  readonly notesHtml = input<string | null>(null);
  readonly closed = output<void>();
}
