import { afterNextRender, Component, ElementRef, input, output, viewChild } from '@angular/core';
import { TranslatePipe } from '../../core/i18n/translate.pipe';

/** Editing a sent message in its card: the field grows with the text, then scrolls. */
@Component({
  selector: 'app-message-editor',
  imports: [TranslatePipe],
  template: `
    <textarea
      #box
      class="edit-input"
      rows="3"
      [attr.aria-label]="'chat.message-text' | t"
      [value]="text()"
      (input)="textChange.emit(box.value)"
      (keydown.escape)="cancelled.emit(); $event.stopPropagation()"
    ></textarea>
    <div class="edit-buttons">
      <button
        type="button"
        class="btn-ghost"
        (click)="cancelled.emit()"
        [attr.aria-label]="'chat.cancel-edit' | t"
      >
        {{ 'common.cancel' | t }}
      </button>
      <button type="button" class="btn-primary" (click)="saved.emit()" [disabled]="!text().trim()">
        {{ 'chat.resend' | t }}
      </button>
    </div>
  `,
  styles: `
    .edit-input {
      display: block;
      width: 100%;
      min-height: 72px;
      max-height: 45vh;
      field-sizing: content;
      resize: none;
      padding: 8px 10px;
      font: inherit;
      font-size: 14px;
      line-height: 1.5;
      color: var(--text-primary);
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: 8px;
    }
    .edit-buttons {
      display: flex;
      justify-content: flex-end;
      gap: 8px;
      margin-top: 8px;
    }
  `,
})
export class MessageEditorComponent {
  readonly text = input.required<string>();
  readonly textChange = output<string>();
  readonly cancelled = output<void>();
  readonly saved = output<void>();

  private readonly box = viewChild.required<ElementRef<HTMLTextAreaElement>>('box');

  constructor() {
    afterNextRender(() => {
      const el = this.box().nativeElement;
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    });
  }
}
