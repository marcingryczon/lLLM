import { Component, computed, input } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/** A unified diff with removed/added lines colored (tool approval, "Pokaż zmiany"). */
@Component({
  selector: 'app-diff-view',
  imports: [TranslatePipe],
  template: `
    <div class="diff" role="region" [attr.aria-label]="'diff.label' | t">
      @for (l of lines(); track $index) {
        <div class="{{ l.kind }}">{{ l.text }}</div>
      }
    </div>
  `,
  styles: `
    :host {
      display: block;
    }
    .diff {
      padding: 6px 0;
      max-height: var(--diff-max-height, 260px);
      overflow: auto;
      border-radius: var(--diff-radius, 8px);
      background: var(--code-bg);
      font: 12px/1.5 var(--font-code);
      white-space: pre;
    }
    .diff > div {
      padding: 0 12px;
      color: var(--text-secondary);
    }
    .del {
      color: var(--danger);
      background: color-mix(in srgb, var(--danger) 14%, transparent);
    }
    .add {
      color: var(--ok);
      background: color-mix(in srgb, var(--ok) 14%, transparent);
    }
    .hunk {
      color: var(--text-muted);
    }
  `,
})
export class DiffViewComponent {
  readonly diff = input.required<string>();
  readonly lines = computed(() =>
    this.diff()
      .split('\n')
      .filter((l) => l && !l.startsWith('---') && !l.startsWith('+++'))
      .map((text) => ({
        text,
        kind: text.startsWith('@@')
          ? 'hunk'
          : text.startsWith('+')
            ? 'add'
            : text.startsWith('-')
              ? 'del'
              : 'ctx',
      })),
  );
}
