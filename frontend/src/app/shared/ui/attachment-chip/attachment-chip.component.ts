import { Component, input, output } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/** A file attached to a message: thumbnail or file icon, name, detail line, optional remove. */
@Component({
  selector: 'app-attachment-chip',
  imports: [TranslatePipe],
  template: `
    <span
      class="chip"
      [class.error]="error()"
      [attr.role]="error() ? 'alert' : null"
      [attr.title]="name()"
    >
      @if (preview(); as src) {
        @if (zoomable()) {
          <button
            type="button"
            class="thumb-btn"
            [attr.aria-label]="'attachment.zoom' | t: { name: name() }"
            (click)="zoom.emit()"
          >
            <img class="thumb" [src]="src" [alt]="name()" />
          </button>
        } @else {
          <img class="thumb" [src]="src" [alt]="name()" />
        }
      } @else {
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
          <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
          <path d="M14 2v6h6" />
        </svg>
      }
      <span class="text">
        <span class="name">{{ name() }}</span>
        <span class="detail">{{ detail() }}</span>
      </span>
      @if (removable()) {
        <button
          type="button"
          class="remove"
          (click)="remove.emit()"
          [attr.aria-label]="'attachment.remove' | t: { name: name() }"
        >
          <svg
            viewBox="0 0 24 24"
            width="12"
            height="12"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            aria-hidden="true"
          >
            <path d="M18 6 6 18M6 6l12 12" />
          </svg>
        </button>
      }
    </span>
  `,
  styles: `
    :host {
      display: inline-flex;
      max-width: 260px;
    }
    .chip {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
      padding: 5px 6px 5px 6px;
      border-radius: 8px;
      border: 1px solid var(--border);
      background: var(--bg-raised);
      color: var(--text-primary);
      font-size: 12px;
    }
    .chip.error {
      color: var(--danger);
      border-color: color-mix(in srgb, var(--danger) 40%, transparent);
      background: color-mix(in srgb, var(--danger) 10%, transparent);
    }
    .thumb {
      width: 32px;
      height: 32px;
      object-fit: cover;
      border-radius: 5px;
      flex: none;
    }
    .thumb-btn {
      display: inline-flex;
      flex: none;
      padding: 0;
      border: 0;
      border-radius: 5px;
      background: none;
      cursor: zoom-in;
    }
    .icon {
      flex: none;
      color: var(--text-muted);
      margin: 0 4px;
    }
    .text {
      display: flex;
      flex-direction: column;
      min-width: 0;
    }
    .name,
    .detail {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .name {
      font-weight: 500;
    }
    .detail {
      color: var(--text-muted);
      font-size: 11px;
    }
    .chip.error .detail {
      color: inherit;
    }
    .remove {
      display: inline-flex;
      padding: 4px;
      border: 0;
      border-radius: 6px;
      background: none;
      color: var(--text-muted);
      cursor: pointer;
    }
    .remove:hover {
      color: var(--danger);
    }
  `,
})
export class AttachmentChipComponent {
  readonly name = input.required<string>();
  /** Second line: kind and size, characters read, or the error. */
  readonly detail = input('');
  /** `data:` URL of an image thumbnail. */
  readonly preview = input<string | null>(null);
  readonly error = input(false);
  readonly removable = input(false);
  /** The thumbnail is a button that asks for an enlarged view (`zoom`). */
  readonly zoomable = input(false);
  readonly zoom = output<void>();
  readonly remove = output<void>();
}
