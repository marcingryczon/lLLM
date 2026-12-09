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
 * Enlarged picture on its own layer: fitted to the window, closed by Esc, ✕ or a click on the
 * backdrop. Focus starts on ✕, Tab stays in the dialog and focus returns to the thumbnail.
 */
@Component({
  selector: 'app-image-viewer',
  imports: [TranslatePipe],
  host: { '(document:keydown.escape)': 'closed.emit()' },
  template: `
    <div class="backdrop" (click)="closed.emit()">
      <div
        #dialog
        class="viewer"
        role="dialog"
        aria-modal="true"
        [attr.aria-label]="name()"
        (keydown)="onKey($event)"
      >
        <div class="bar" (click)="$event.stopPropagation()">
          <span class="name">{{ name() }}</span>
          <button
            #closeBtn
            type="button"
            class="close"
            [attr.aria-label]="'common.close' | t"
            (click)="closed.emit()"
          >
            <svg
              viewBox="0 0 24 24"
              width="16"
              height="16"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              aria-hidden="true"
            >
              <path d="M18 6 6 18M6 6l12 12" />
            </svg>
          </button>
        </div>
        <div class="stage">
          <img [src]="src()" [alt]="name()" (click)="$event.stopPropagation()" />
        </div>
      </div>
    </div>
  `,
  styles: `
    .backdrop {
      position: fixed;
      inset: 0;
      z-index: 30;
      background: rgba(0, 0, 0, 0.72);
    }
    .viewer {
      display: flex;
      flex-direction: column;
      height: 100%;
      padding: 16px;
      box-sizing: border-box;
    }
    .bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      color: #fff;
      font-size: 13px;
    }
    .name {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .close {
      display: inline-flex;
      padding: 8px;
      border: 0;
      border-radius: 8px;
      color: #fff;
      background: rgba(255, 255, 255, 0.14);
      cursor: pointer;
    }
    .close:hover {
      background: rgba(255, 255, 255, 0.26);
    }
    .stage {
      flex: 1;
      min-height: 0;
      display: grid;
      place-items: center;
      padding-top: 12px;
    }
    img {
      max-width: 100%;
      max-height: 100%;
      object-fit: contain;
      border-radius: 6px;
      box-shadow: var(--shadow);
    }
  `,
})
export class ImageViewerComponent implements AfterViewInit, OnDestroy {
  /** `data:` URL of the full picture. */
  readonly src = input.required<string>();
  readonly name = input.required<string>();
  readonly closed = output<void>();
  private readonly dialog = viewChild.required<ElementRef<HTMLElement>>('dialog');
  private readonly closeBtn = viewChild.required<ElementRef<HTMLButtonElement>>('closeBtn');
  private readonly back = focusReturn();

  ngAfterViewInit(): void {
    this.closeBtn().nativeElement.focus();
  }

  ngOnDestroy(): void {
    this.back.restore();
  }

  onKey(e: KeyboardEvent): void {
    trapTab(e, this.dialog().nativeElement);
  }
}
