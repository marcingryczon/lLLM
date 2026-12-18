import {
  AfterViewInit,
  Component,
  ElementRef,
  OnDestroy,
  computed,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { focusReturn, trapTab } from '../focus-trap';
import type { RequestEntry } from '../../../core/types';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { currentLanguage, fmt, t } from '../../../core/i18n/i18n';

const KINDS = ['chat', 'summary', 'title', 'agent'];
const num = (n: number) => fmt(n).replace(/\s/g, ' ');
const seconds = (ms: number) => `${fmt(ms / 1000, 1)} s`;

/** "agent · krok 3", "streszczenie", "tytuł", "czat". */
export function kindLabel(e: RequestEntry): string {
  const k = KINDS.includes(e.kind) ? t(`inspector.kind-${e.kind}`) : e.kind;
  return e.kind === 'agent' && e.step ? t('inspector.agent-step', { kind: k, step: e.step }) : k;
}

/** "14 811 → 153 tok", or what the request is waiting for. */
export function tokensLabel(e: RequestEntry): string {
  if (e.error) return t('inspector.error');
  if (!e.done) return t('inspector.waiting');
  const s = e.stats;
  if (s?.promptTokens == null) {
    return t(e.state === 'cancelled' ? 'inspector.cancelled' : 'inspector.no-counts');
  }
  return `${num(s.promptTokens)} → ${num(s.completionTokens ?? 0)} tok`;
}

/**
 * Request inspector (`Dialog · Inspektor zapytań` mockup): the session's last requests to the
 * model, the selected one's body as sent and what came back. Esc, the backdrop or "Zamknij" closes.
 */
@Component({
  selector: 'app-request-inspector',
  imports: [TranslatePipe],
  host: { '(document:keydown.escape)': 'closed.emit()' },
  template: `
    <div class="backdrop" (click)="closed.emit()">
      <div
        #dialog
        class="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="inspector-title"
        (click)="$event.stopPropagation()"
        (keydown)="onKey($event)"
      >
        <header class="head">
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
            <path d="m18 16 4-4-4-4M6 8l-4 4 4 4M14.5 4l-5 16" />
          </svg>
          <div class="head-text">
            <h2 id="inspector-title">{{ 'inspector.title' | t }}</h2>
            <p>{{ 'inspector.intro' | t }}</p>
          </div>
          <button
            type="button"
            class="icon-btn"
            [attr.aria-label]="'common.close' | t"
            (click)="closed.emit()"
          >
            ×
          </button>
        </header>
        @if (entries().length === 0) {
          <p class="empty">{{ 'inspector.empty' | t }}</p>
        } @else {
          <div class="body">
            <div class="list" role="listbox" [attr.aria-label]="'inspector.list' | t">
              @for (e of entries(); track e.id) {
                <div
                  class="row"
                  role="option"
                  [attr.aria-selected]="e.id === current()?.id"
                  tabindex="0"
                  [attr.aria-label]="kindLabel(e) + ', ' + time(e.atMs) + ', ' + tokensLabel(e)"
                  (click)="selectedId.set(e.id)"
                  (keydown.enter)="selectedId.set(e.id)"
                >
                  <span class="row-top"
                    ><strong>{{ kindLabel(e) }}</strong
                    ><time>{{ time(e.atMs) }}</time></span
                  >
                  <span class="row-tok" [class.err]="e.error">{{ tokensLabel(e) }}</span>
                </div>
              }
            </div>
            @if (current(); as e) {
              <section class="detail">
                <div class="meta">
                  @for (m of meta(); track m.text) {
                    <span
                      class="chip"
                      [class.ok]="m.tone === 'ok'"
                      [class.err]="m.tone === 'err'"
                      >{{ m.text }}</span
                    >
                  }
                </div>
                @if (e.error) {
                  <p class="error" role="alert">{{ e.error }}</p>
                }
                <div class="tabs" role="tablist">
                  <button
                    type="button"
                    role="tab"
                    [attr.aria-selected]="tab() === 'request'"
                    (click)="tab.set('request')"
                  >
                    {{ 'inspector.request' | t }}
                  </button>
                  <button
                    type="button"
                    role="tab"
                    [attr.aria-selected]="tab() === 'response'"
                    (click)="tab.set('response')"
                  >
                    {{ 'inspector.response' | t }}
                  </button>
                </div>
                <div class="panel">
                  <div class="panel-head">
                    <span>{{
                      tab() === 'request' ? 'JSON · ' + size() : ('inspector.response-text' | t)
                    }}</span>
                    <button type="button" class="copy" (click)="copy.emit(shown())">
                      {{ 'common.copy' | t }}
                    </button>
                  </div>
                  <pre data-testid="inspector-body">{{ shown() }}</pre>
                </div>
              </section>
            }
          </div>
        }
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
      width: min(880px, calc(100% - 32px));
      height: min(620px, calc(100vh - 64px));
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
      padding: 16px 20px;
      border-bottom: 1px solid var(--border);
      color: var(--accent);
    }
    .head-text {
      flex: 1;
      min-width: 0;
    }
    h2 {
      margin: 0;
      font-size: 16px;
      font-weight: 600;
      color: var(--text-primary);
    }
    .head-text p,
    .empty {
      margin: 2px 0 0;
      font-size: 12px;
      color: var(--text-muted);
    }
    .empty {
      padding: 24px 20px;
      font-size: 13px;
    }
    .body {
      flex: 1;
      min-height: 0;
      display: flex;
    }
    .list {
      width: 230px;
      flex-shrink: 0;
      overflow-y: auto;
      padding: 8px;
      border-right: 1px solid var(--border);
    }
    .row {
      display: flex;
      flex-direction: column;
      gap: 3px;
      padding: 8px 10px;
      border-radius: 8px;
      cursor: pointer;
    }
    .row:hover,
    .row:focus-visible {
      background: var(--bg-raised);
      outline: none;
    }
    .row[aria-selected='true'] {
      background: var(--accent-soft);
      strong {
        color: var(--accent);
      }
    }
    .row-top {
      display: flex;
      justify-content: space-between;
      gap: 8px;
      font-size: 13px;
      color: var(--text-primary);
    }
    time {
      font: 11px var(--font-code);
      color: var(--text-muted);
    }
    .row-tok {
      font-size: 11.5px;
      color: var(--text-secondary);
    }
    .err {
      color: var(--danger) !important;
    }
    .detail {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 10px;
      padding: 14px 18px;
    }
    .meta {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
    }
    .chip {
      padding: 2px 8px;
      border: 1px solid var(--border);
      border-radius: 6px;
      font: 11.5px var(--font-code);
      color: var(--text-secondary);
    }
    .chip.ok {
      color: var(--ok);
    }
    .error {
      margin: 0;
      font-size: 12.5px;
      color: var(--danger);
    }
    .tabs {
      display: flex;
      gap: 4px;
    }
    .tabs button {
      padding: 4px 12px;
      font: inherit;
      font-size: 12.5px;
      color: var(--text-muted);
      background: none;
      border: 0;
      border-radius: 6px;
      cursor: pointer;
    }
    .tabs button[aria-selected='true'] {
      color: var(--text-primary);
      font-weight: 600;
      background: var(--bg-raised);
    }
    .panel {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
      background: var(--bg-input);
      border: 1px solid var(--border);
      border-radius: 8px;
    }
    .panel-head {
      display: flex;
      justify-content: space-between;
      align-items: center;
      padding: 5px 12px;
      border-bottom: 1px solid var(--border);
      font: 11px var(--font-code);
      color: var(--text-muted);
    }
    .copy {
      font: inherit;
      color: var(--text-muted);
      background: none;
      border: 0;
      cursor: pointer;
    }
    .copy:hover {
      color: var(--text-primary);
    }
    pre {
      flex: 1;
      min-height: 0;
      margin: 0;
      padding: 10px 14px;
      overflow: auto;
      font: 12px/1.55 var(--font-code);
      color: var(--text-secondary);
      white-space: pre-wrap;
      word-break: break-word;
    }
  `,
})
export class RequestInspectorComponent implements AfterViewInit, OnDestroy {
  private readonly dialog = viewChild.required<ElementRef<HTMLElement>>('dialog');
  private readonly back = focusReturn();

  /** Focus starts on the chosen request (or "Zamknij" when there is none). */
  ngAfterViewInit(): void {
    const root = this.dialog().nativeElement;
    (
      root.querySelector<HTMLElement>('.row[aria-selected=true]') ??
      root.querySelector<HTMLElement>('button')
    )?.focus();
  }

  ngOnDestroy(): void {
    this.back.restore();
  }

  onKey(e: KeyboardEvent): void {
    trapTab(e, this.dialog().nativeElement);
  }

  /** Newest first (as `request_log` returns them). */
  readonly entries = input<RequestEntry[]>([]);
  readonly closed = output<void>();
  /** Text to copy (the parent owns the clipboard). */
  readonly copy = output<string>();

  readonly kindLabel = kindLabel;
  readonly tokensLabel = tokensLabel;
  readonly selectedId = signal<number | null>(null);
  readonly tab = signal<'request' | 'response'>('request');

  /** The chosen request, else the newest. */
  readonly current = computed(() => {
    const all = this.entries();
    return all.find((e) => e.id === this.selectedId()) ?? all[0] ?? null;
  });

  readonly shown = computed(() => {
    const e = this.current();
    if (!e) return '';
    return this.tab() === 'request'
      ? e.request
      : (e.response ?? t(e.done ? 'inspector.no-content' : 'inspector.waiting-long'));
  });

  readonly size = computed(() => {
    const kb = new Blob([this.current()?.request ?? '']).size / 1024;
    return kb < 1 ? `${Math.round(kb * 1024)} B` : `${fmt(kb, 1)} kB`;
  });

  readonly meta = computed(() => {
    const e = this.current();
    if (!e) return [];
    const out: { text: string; tone?: 'ok' | 'err' }[] = [{ text: `POST ${this.path(e.url)}` }];
    if (e.status != null) out.push({ text: String(e.status), tone: e.status < 400 ? 'ok' : 'err' });
    // What happened to the request, apart from what the server answered.
    if (e.state === 'cancelled') out.push({ text: t('inspector.cancelled') });
    const s = e.stats;
    if (s?.firstTokenMs != null)
      out.push({ text: t('inspector.first-token', { time: seconds(s.firstTokenMs) }) });
    if (s?.completionTokens && s.genMs) {
      out.push({
        text: `${fmt((s.completionTokens * 1000) / s.genMs, 1)} tok/s`,
      });
    }
    if (e.finishReason) out.push({ text: e.finishReason });
    return out;
  });

  time(ms: number): string {
    return new Date(ms).toLocaleTimeString(currentLanguage(), {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
  }

  private path(url: string): string {
    try {
      return new URL(url).pathname;
    } catch {
      return url;
    }
  }
}
