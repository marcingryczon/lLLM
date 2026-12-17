import {
  Component,
  ElementRef,
  afterNextRender,
  computed,
  inject,
  input,
  output,
  viewChild,
} from '@angular/core';
import { DomSanitizer, type SafeResourceUrl } from '@angular/platform-browser';
import { ARTIFACT_ESCAPE } from '../../../core/artifact-escape';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/** Only pages served by the app's own `artifact` scheme are ever loaded into the frame. */
const ARTIFACT_ORIGIN = 'http://artifact.localhost/';

/**
 * Artifact preview beside the chat (mockup `Czat v10 · podgląd artefaktu`): a sandboxed
 * frame (`allow-scripts` only — opaque origin, no access to the app) showing a page served
 * with its own strict CSP (`src-tauri/src/artifact.rs`), or the error when a diagram
 * could not be drawn. Esc or ✕ closes it; focus starts on the panel.
 */
@Component({
  selector: 'app-artifact-panel',
  imports: [TranslatePipe],
  host: { '(window:message)': 'onMessage($event)' },
  template: `
    <section
      #panel
      class="panel"
      tabindex="-1"
      [attr.aria-label]="'artifact.label' | t"
      (keydown)="onKey($event)"
    >
      <header class="head">
        <svg
          viewBox="0 0 24 24"
          width="15"
          height="15"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <rect x="3" y="4" width="18" height="16" rx="2" />
          <path d="M3 9h18M7 6.5h.01M10 6.5h.01" />
        </svg>
        <h2>{{ 'artifact.title' | t }}</h2>
        <span class="kind">{{ kind() }}</span>
        <span class="spacer"></span>
        @if (!error()) {
          <button
            type="button"
            class="msg-icon tip-below"
            [attr.aria-label]="'artifact.reload' | t"
            [attr.data-tip]="'artifact.reload' | t"
            (click)="reload.emit()"
          >
            <svg
              viewBox="0 0 24 24"
              width="15"
              height="15"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M21 12a9 9 0 1 1-3-6.7L21 8" />
              <path d="M21 3v5h-5" />
            </svg>
          </button>
        }
        <button
          type="button"
          class="msg-icon tip-below"
          [attr.aria-label]="'artifact.copy' | t"
          [attr.data-tip]="'artifact.copy' | t"
          (click)="copy.emit()"
        >
          <svg
            viewBox="0 0 24 24"
            width="15"
            height="15"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <rect x="9" y="9" width="11" height="11" rx="2" />
            <path d="M5 15V5a2 2 0 0 1 2-2h10" />
          </svg>
        </button>
        <button
          type="button"
          class="msg-icon tip-below"
          [attr.aria-label]="'artifact.save' | t"
          [attr.data-tip]="'artifact.save' | t"
          (click)="save.emit()"
        >
          <svg
            viewBox="0 0 24 24"
            width="15"
            height="15"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M12 3v12m0 0-4-4m4 4 4-4M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />
          </svg>
        </button>
        <button
          type="button"
          class="msg-icon tip-below"
          [attr.aria-label]="'artifact.close' | t"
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
      @if (error(); as e) {
        <p class="error" role="alert">
          <svg
            viewBox="0 0 24 24"
            width="15"
            height="15"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path
              d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0ZM12 9v4M12 17h.01"
            />
          </svg>
          <span>{{
            (kind() === 'mermaid' ? 'artifact.diagram-failed' : 'artifact.preview-failed')
              | t: { error: e }
          }}</span>
        </p>
      } @else if (safeUrl(); as src) {
        <iframe
          class="frame"
          [src]="src"
          sandbox="allow-scripts"
          [title]="'artifact.label' | t"
          referrerpolicy="no-referrer"
        ></iframe>
        <p class="note">
          <svg
            viewBox="0 0 24 24"
            width="13"
            height="13"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z" />
            <path d="m9 12 2 2 4-4" />
          </svg>
          {{ 'artifact.sandbox-note' | t }}
        </p>
      } @else {
        <p class="wait">{{ 'artifact.preparing' | t }}</p>
      }
    </section>
  `,
  styles: `
    :host {
      display: flex;
      width: min(520px, 46%);
      min-width: 300px;
      border-left: 1px solid var(--border);
    }
    .panel {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-width: 0;
      background: var(--bg-panel);
      outline-offset: -2px;
    }
    .head {
      display: flex;
      align-items: center;
      gap: 6px;
      height: 44px;
      padding: 0 8px 0 14px;
      border-bottom: 1px solid var(--border);
      color: var(--text-secondary);
      flex-shrink: 0;
    }
    h2 {
      margin: 0;
      font-size: 13px;
      font-weight: 600;
      color: var(--text-primary);
    }
    .kind {
      font-size: 10.5px;
      font-weight: 700;
      letter-spacing: 0.07em;
      text-transform: uppercase;
      padding: 2px 6px;
      border-radius: 5px;
      background: var(--bg-raised);
    }
    .spacer {
      flex: 1;
    }
    .frame {
      flex: 1;
      width: 100%;
      border: 0;
      background: #fff;
    }
    .note,
    .error,
    .wait {
      display: flex;
      align-items: flex-start;
      gap: 6px;
      margin: 0;
      font-size: 11.5px;
      color: var(--text-muted);
    }
    .note {
      align-items: center;
      padding: 8px 14px;
      border-top: 1px solid var(--border);
    }
    .error {
      padding: 16px;
      font-size: 13px;
      color: var(--text-primary);
    }
    .error svg {
      flex-shrink: 0;
      margin-top: 1px;
      color: var(--danger);
    }
    .wait {
      padding: 16px;
    }
    @media (max-width: 900px) {
      :host {
        position: absolute;
        inset: 0 0 0 auto;
        width: 100%;
        z-index: 30;
        border-left: 0;
      }
    }
  `,
})
export class ArtifactPanelComponent {
  readonly kind = input.required<string>();
  /** Address from `put_artifact` (`null` while it is being prepared). */
  readonly url = input<string | null>(null);
  readonly error = input<string | null>(null);

  readonly reload = output<void>();
  readonly copy = output<void>();
  readonly save = output<void>();
  readonly closed = output<void>();

  private readonly sanitizer = inject(DomSanitizer);
  private readonly panel = viewChild.required<ElementRef<HTMLElement>>('panel');

  /** Trusted only for the app's own preview origin; anything else is not loaded. */
  readonly safeUrl = computed<SafeResourceUrl | null>(() => {
    const url = this.url();
    return url && url.startsWith(ARTIFACT_ORIGIN)
      ? this.sanitizer.bypassSecurityTrustResourceUrl(url)
      : null;
  });

  constructor() {
    afterNextRender(() => this.panel().nativeElement.focus());
  }

  /** Esc pressed inside the frame (the page cannot do more than ask to be closed). */
  onMessage(event: MessageEvent): void {
    const frame = this.panel().nativeElement.querySelector('iframe');
    if (event.data === ARTIFACT_ESCAPE && frame && event.source === frame.contentWindow) {
      this.closed.emit();
    }
  }

  onKey(event: KeyboardEvent): void {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    this.closed.emit();
  }
}
