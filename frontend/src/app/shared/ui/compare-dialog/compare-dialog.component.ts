import {
  AfterViewInit,
  Component,
  ElementRef,
  OnDestroy,
  input,
  output,
  viewChild,
} from '@angular/core';
import type { SafeHtml } from '@angular/platform-browser';
import type { ReplyVersion } from '../../../core/types';
import { statsLabel } from '../../../features/chat/stats';
import { focusReturn, focusables, trapTab } from '../focus-trap';
import { copyText } from '../../../core/clipboard';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { t } from '../../../core/i18n/i18n';

/** One column: the version and its answer as HTML from `MarkdownService`. */
export interface CompareColumn {
  version: ReplyVersion;
  html: SafeHtml | string;
}

/**
 * "Porównanie odpowiedzi" (mockup `Czat v11 · porównanie modeli`): every version of the last
 * reply side by side — model, stats, answer — and „Wybierz tę” to show one in the chat.
 * Esc / ✕ / the backdrop close it; Tab stays inside; focus returns to where it was.
 */
@Component({
  selector: 'app-compare-dialog',
  imports: [TranslatePipe],
  host: { '(document:keydown.escape)': 'closed.emit()' },
  template: `
    <div class="backdrop" (click)="closed.emit()">
      <div
        #dialog
        class="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="compare-title"
        (click)="$event.stopPropagation()"
        (keydown)="onKey($event)"
      >
        <header class="head">
          <svg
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
            <rect x="3" y="3" width="18" height="18" rx="2" />
            <path d="M12 3v18" />
          </svg>
          <div class="titles">
            <h2 id="compare-title">{{ 'compare.title' | t }}</h2>
            <p class="question">{{ 'compare.question' | t: { question: question() } }}</p>
          </div>
          <button
            type="button"
            class="msg-icon tip-below"
            [attr.aria-label]="'common.close' | t"
            [attr.data-tip]="'common.close-esc' | t"
            (click)="closed.emit()"
          >
            <svg
              viewBox="0 0 24 24"
              width="15"
              height="15"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              aria-hidden="true"
            >
              <path d="M18 6 6 18M6 6l12 12" />
            </svg>
          </button>
        </header>
        <div class="columns">
          @for (c of columns(); track c.version.index) {
            <section
              class="col"
              [attr.aria-label]="
                'compare.version'
                  | t
                    : {
                        n: c.version.index,
                        model: c.version.model || ('compare.unknown-model' | t),
                      }
              "
            >
              <div class="col-head">
                <div class="model">
                  <strong>{{ c.version.model || ('compare.unknown-model' | t) }}</strong>
                  @if (c.version.current) {
                    <span class="badge">{{ 'compare.on-screen' | t }}</span>
                  }
                </div>
                <p class="stats">{{ details(c.version) }}</p>
              </div>
              <div
                class="msg-content body"
                [innerHTML]="c.html"
                (click)="onBodyClick($event)"
              ></div>
              <div class="col-foot">
                <button
                  type="button"
                  class="pick"
                  [class.btn-primary]="!c.version.current"
                  [class.btn-ghost]="c.version.current"
                  [disabled]="c.version.current"
                  (click)="pick.emit(c.version.index)"
                >
                  <svg
                    viewBox="0 0 24 24"
                    width="14"
                    height="14"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2.4"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <path d="M20 6 9 17l-5-5" />
                  </svg>
                  {{ (c.version.current ? 'compare.picked' : 'compare.pick') | t }}
                </button>
              </div>
            </section>
          }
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
      display: flex;
      flex-direction: column;
      width: min(1200px, calc(100% - 32px));
      height: min(720px, calc(100vh - 64px));
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: 14px;
      box-shadow: var(--shadow);
      overflow: hidden;
    }
    .head {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 14px 12px 14px 18px;
      border-bottom: 1px solid var(--border);
      color: var(--text-secondary);
      flex-shrink: 0;
    }
    .titles {
      flex: 1;
      min-width: 0;
    }
    h2 {
      margin: 0;
      font-size: 15px;
      font-weight: 600;
      color: var(--text-primary);
    }
    .question {
      margin: 2px 0 0;
      font-size: 12px;
      color: var(--text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .columns {
      flex: 1;
      min-height: 0;
      display: flex;
      overflow-x: auto;
    }
    .col {
      flex: 1 0 320px;
      display: flex;
      flex-direction: column;
      min-width: 0;
      border-right: 1px solid var(--border);
    }
    .col:last-child {
      border-right: 0;
    }
    .col-head {
      padding: 12px 16px;
      border-bottom: 1px solid var(--border);
    }
    .model {
      display: flex;
      align-items: center;
      gap: 8px;
      font-size: 13px;
      color: var(--text-primary);
    }
    .badge {
      padding: 2px 6px;
      border-radius: 5px;
      font-size: 11px;
      background: var(--accent-soft);
      color: var(--accent);
    }
    .stats {
      margin: 4px 0 0;
      font-size: 12px;
      color: var(--text-muted);
    }
    .body {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      padding: 12px 16px;
      font-size: 13.5px;
    }
    .body ::ng-deep .code-preview {
      display: none;
    }
    .col-foot {
      padding: 10px 16px;
      border-top: 1px solid var(--border);
    }
    .pick {
      padding: 6px 12px;
      gap: 6px;
    }
  `,
})
export class CompareDialogComponent implements AfterViewInit, OnDestroy {
  readonly question = input('');
  readonly columns = input.required<CompareColumn[]>();
  /** Version number (1-based) to show in the chat. */
  readonly pick = output<number>();
  readonly closed = output<void>();

  private readonly dialog = viewChild.required<ElementRef<HTMLElement>>('dialog');
  private readonly back = focusReturn();

  ngAfterViewInit(): void {
    const root = this.dialog().nativeElement;
    (
      root.querySelector<HTMLElement>('button.pick:not([disabled])') ?? focusables(root)[0]
    )?.focus();
  }

  ngOnDestroy(): void {
    this.back.restore();
  }

  onKey(e: KeyboardEvent): void {
    trapTab(e, this.dialog().nativeElement);
  }

  /** "Kopiuj kod" on a code panel inside an answer. */
  onBodyClick(e: Event): void {
    const btn = (e.target as HTMLElement | null)?.closest?.('button.code-copy');
    const code = btn?.closest('.code-block')?.querySelector('pre code')?.textContent;
    if (code != null) void copyText(code);
  }

  /** "312 tokenów · 52,1 tok/s · 1. token po 0,4 s · 2 kroki narzędzi · przerwana". */
  details(v: ReplyVersion): string {
    const parts = [statsLabel(v.stats)];
    if (v.toolSteps > 0) parts.push(t('compare.tool-steps', { count: v.toolSteps }));
    if (v.cancelled) parts.push(t('compare.cancelled'));
    return parts.filter(Boolean).join(' · ');
  }
}
