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
  templateUrl: './artifact-panel.component.html',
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
