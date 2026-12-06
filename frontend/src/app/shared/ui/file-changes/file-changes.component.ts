import { Component, input, signal } from '@angular/core';
import type { FileChange } from '../../../core/types';
import { DiffViewComponent } from '../diff-view/diff-view.component';

const STATUS: Record<string, string> = {
  created: 'nowy',
  modified: 'zmieniony',
  deleted: 'usunięty',
  unchanged: 'bez zmian',
};

/** "Pokaż zmiany" under an agent reply: one row per file, its diff expandable. */
@Component({
  selector: 'app-file-changes',
  imports: [DiffViewComponent],
  template: `
    <div class="files">
      @for (c of changes(); track c.path; let i = $index) {
        @let open = isOpen(i);
        <button type="button" class="file" [attr.aria-expanded]="open" (click)="toggle(i)">
          <span class="chevron" aria-hidden="true">{{ open ? '▾' : '▸' }}</span>
          <span class="badge {{ c.status }}">{{ label(c.status) }}</span>
          <span class="path">{{ c.path }}</span>
          <span class="add">+{{ c.added }}</span>
          <span class="del">−{{ c.removed }}</span>
        </button>
        @if (open) {
          @if (c.diff) {
            <app-diff-view [diff]="c.diff" />
          } @else {
            <p class="none">{{ c.status === 'unchanged' ? 'Plik jest taki jak przed odpowiedzią.' : 'Plik binarny — brak podglądu.' }}</p>
          }
        }
      }
    </div>
  `,
  styles: `
    :host { display: block; margin: 8px 0 4px; --diff-radius: 0; --diff-max-height: 360px; }
    .files { border: 1px solid var(--border); border-radius: 8px; overflow: hidden; }
    .file {
      display: flex;
      align-items: center;
      gap: 10px;
      width: 100%;
      padding: 7px 12px;
      font: inherit;
      font-size: 12px;
      text-align: left;
      color: var(--text-primary);
      background: var(--bg-panel);
      border: 0;
      border-top: 1px solid var(--border);
      cursor: pointer;
      &:first-child { border-top: 0; }
      &:hover { background: var(--bg-elevated); }
      &:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
    }
    .chevron { color: var(--text-muted); }
    .badge { padding: 1px 6px; border-radius: 4px; font-size: 11px; color: var(--warning); background: var(--warning-soft); }
    .badge.created { color: var(--accent); background: var(--accent-soft); }
    .badge.deleted { color: var(--danger); background: color-mix(in srgb, var(--danger) 14%, transparent); }
    .badge.unchanged { color: var(--text-muted); background: var(--bg-elevated); }
    .path { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-family: var(--font-code); }
    .add, .del { font-family: var(--font-code); }
    .add { color: var(--ok); }
    .del { color: var(--danger); }
    .none { margin: 0; padding: 8px 12px; font-size: 12px; color: var(--text-muted); background: var(--code-bg); }
  `,
})
export class FileChangesComponent {
  readonly changes = input.required<FileChange[]>();
  /** Expanded rows; the first file starts open. */
  private readonly open = signal<ReadonlySet<number>>(new Set([0]));

  isOpen(i: number): boolean {
    return this.open().has(i);
  }

  toggle(i: number): void {
    this.open.update(s => {
      const next = new Set(s);
      if (!next.delete(i)) next.add(i);
      return next;
    });
  }

  label(status: string): string {
    return STATUS[status] ?? status;
  }
}
