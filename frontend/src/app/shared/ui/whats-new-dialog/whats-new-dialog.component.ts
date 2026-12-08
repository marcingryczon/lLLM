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

/** "Co nowego" after an update (`Dialog · Co nowego` mockup). Esc, the backdrop or OK closes it. */
@Component({
  selector: 'app-whats-new-dialog',
  imports: [TranslatePipe],
  host: { '(document:keydown.escape)': 'closed.emit()' },
  template: `
    <div class="backdrop" (click)="closed.emit()">
      <div
        #dialog
        class="dialog"
        [class.wide]="wide()"
        role="dialog"
        aria-modal="true"
        aria-labelledby="whats-new-title"
        (click)="$event.stopPropagation()"
        (keydown)="onKey($event)"
      >
        <div class="head">
          <svg
            viewBox="0 0 24 24"
            width="18"
            height="18"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path
              d="M12 3l1.9 5.8L20 10.7l-6.1 1.9L12 18.5l-1.9-5.9L4 10.7l6.1-1.9zM5 3v4M3 5h4M19 17v4M17 19h4"
            />
          </svg>
          <h2 id="whats-new-title" class="title">
            {{ heading() ?? ('whats-new.updated' | t: { version: version() }) }}
          </h2>
        </div>
        @if (notesHtml()) {
          @if (!heading()) {
            <p class="lead">{{ 'whats-new.lead' | t }}</p>
          }
          <div class="markdown notes" [innerHTML]="notesHtml()"></div>
        }
        <div class="actions">
          <button #ok type="button" class="btn-primary" (click)="closed.emit()">OK</button>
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
    /* Title and "OK" stay put; only the notes scroll. */
    .dialog {
      display: flex;
      flex-direction: column;
      width: min(440px, calc(100% - 32px));
      max-height: calc(100vh - 64px);
      overflow: hidden;
      padding: 24px;
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: 14px;
      box-shadow: var(--shadow);
    }
    .head {
      flex-shrink: 0;
      display: flex;
      align-items: center;
      gap: 10px;
      color: var(--accent);
    }
    .title {
      margin: 0;
      font-size: 16px;
      font-weight: 600;
      color: var(--text-primary);
    }
    .lead {
      flex-shrink: 0;
      margin: 14px 0 6px;
      font-size: 13px;
      color: var(--text-secondary);
    }
    .notes {
      flex: 1 1 auto;
      min-height: 0;
      overflow-y: auto;
      margin-top: 8px;
      padding-right: 6px;
      font-size: 13px;
    }
    .actions {
      flex-shrink: 0;
      display: flex;
      justify-content: flex-end;
      padding-top: 16px;
    }
    .wide {
      width: min(760px, calc(100% - 32px));
      padding: 24px 28px;
    }
    .wide .actions {
      margin-top: 4px;
      border-top: 1px solid var(--border);
    }
    .wide .notes {
      font-size: 13.5px;
      line-height: 1.6;
    }
    /* The notes are [innerHTML]: their elements carry no _ngcontent attribute, hence ::ng-deep. */
    .notes ::ng-deep h3 {
      margin: 14px 0 4px;
      font-size: 13px;
      color: var(--text-primary);
    }
    .wide .notes ::ng-deep h3 {
      margin: 20px 0 6px;
      padding-top: 14px;
      border-top: 1px solid var(--border);
      font-family: var(--font-code);
      font-size: 14px;
      color: var(--accent);
    }
    .wide .notes ::ng-deep h3:first-child {
      margin-top: 4px;
      padding-top: 0;
      border-top: 0;
    }
  `,
})
export class WhatsNewDialogComponent implements AfterViewInit, OnDestroy {
  private readonly dialog = viewChild.required<ElementRef<HTMLElement>>('dialog');
  private readonly ok = viewChild.required<ElementRef<HTMLButtonElement>>('ok');
  private readonly back = focusReturn();

  ngAfterViewInit(): void {
    this.ok().nativeElement.focus();
  }

  ngOnDestroy(): void {
    this.back.restore();
  }

  onKey(e: KeyboardEvent): void {
    trapTab(e, this.dialog().nativeElement);
  }

  readonly version = input<string>('');
  /** Own title (e.g. the full history from Ustawienia → Aktualizacje) instead of "Zaktualizowano…". */
  readonly heading = input<string | null>(null);
  /** A long text (the whole history): a wider dialog with each version as its own section. */
  readonly wide = input(false);
  /** Release notes as HTML from `MarkdownService` (Angular sanitizes `[innerHTML]` again). */
  readonly notesHtml = input<string | null>(null);
  readonly closed = output<void>();
}
