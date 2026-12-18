import { Component, ElementRef, inject, input, linkedSignal, signal } from '@angular/core';
import type { DiffHunk, FileChange } from '../../../core/types';
import { DiffViewComponent } from '../diff-view/diff-view.component';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { t } from '../../../core/i18n/i18n';

const STATUS = ['created', 'modified', 'deleted', 'unchanged'];

/** A hunk on screen, or the place of one that was reverted (mockup `Czat v16`). */
interface Item {
  /** Old-side range (`-a,b`): stays the same when another hunk of the file is reverted. */
  key: string;
  start: number;
  hunk: DiffHunk | null;
}

/** `@@ -12,2 +13,2 @@` → key `-12,2`, start 12. */
function oldSide(header: string): { key: string; start: number } {
  const m = /^@@ -(\d+)(,\d+)?/.exec(header);
  return m ? { key: `-${m[1]}${m[2] ?? ''}`, start: Number(m[1]) } : { key: header, start: 0 };
}

/**
 * "Pokaż zmiany" under an agent reply: one row per file, its diff in hunks. Each hunk can be kept
 * (only marked) or reverted (`revertHunk`), a whole file reverted (`revertFile`). The callbacks come
 * from the chat, so this stays a component without services.
 */
@Component({
  selector: 'app-file-changes',
  imports: [TranslatePipe, DiffViewComponent],
  template: `
    <div class="files">
      @for (c of files(); track c.path; let i = $index) {
        @let open = isOpen(i);
        <div class="row">
          <button type="button" class="file" [attr.aria-expanded]="open" (click)="toggle(i)">
            <span class="chevron" aria-hidden="true">{{ open ? '▾' : '▸' }}</span>
            <span class="badge {{ c.status }}">{{ label(c.status) }}</span>
            @if (later(c)) {
              <span class="badge later">{{ 'files.changed-later-badge' | t }}</span>
            }
            <span class="path" [title]="c.path"
              ><span class="dir">{{ folder(c.path) }}</span
              ><span class="name">{{ fileName(c.path) }}</span></span
            >
            <span class="add">+{{ c.added }}</span>
            <span class="del">−{{ c.removed }}</span>
          </button>
          @if (revertFile() && c.status !== 'unchanged') {
            <button
              type="button"
              class="act"
              [disabled]="busy()"
              [attr.aria-label]="
                (later(c) ? 'files.revert-file-anyway-of' : 'files.revert-file-of')
                  | t: { path: c.path }
              "
              (click)="undoFile(c)"
            >
              {{ (later(c) ? 'files.revert-anyway' : 'files.revert-file') | t }}
            </button>
          }
        </div>
        @if (open && later(c)) {
          <div class="later-note" role="note">
            {{ (c.since === 'unknown' ? 'files.state-unknown' : 'files.changed-later') | t }}
            @if (c.later; as diff) {
              <details>
                <summary>{{ 'files.show-later' | t }}</summary>
                <app-diff-view [diff]="diff" [path]="c.path" />
              </details>
            }
          </div>
        }
        @if (open) {
          @if (c.hunks.length || reverted().get(c.path)?.length) {
            @for (it of items(c); track it.key) {
              @let k = c.path + '|' + it.key;
              @if (it.hunk; as h) {
                <div
                  class="hunk"
                  role="group"
                  [attr.aria-label]="'files.hunk' | t: { range: h.header }"
                  [attr.data-hunk]="k"
                  [class.kept]="kept().has(k)"
                >
                  <div class="head">
                    <span class="range">{{ h.header }}</span>
                    @if (kept().has(k)) {
                      <span class="state ok">{{ 'files.kept' | t }}</span>
                    } @else {
                      <button
                        type="button"
                        class="act keep"
                        [attr.aria-label]="'files.keep-hunk' | t: { range: h.header }"
                        (click)="keep(k)"
                      >
                        {{ 'files.keep' | t }}
                      </button>
                      @if (revertHunk()) {
                        <button
                          type="button"
                          class="act"
                          [disabled]="busy()"
                          [attr.aria-label]="
                            (later(c) ? 'files.revert-hunk-anyway' : 'files.revert-hunk')
                              | t: { range: h.header }
                          "
                          (click)="undoHunk(c, h, it.key)"
                        >
                          {{ (later(c) ? 'files.revert-anyway' : 'files.revert') | t }}
                        </button>
                      }
                    }
                  </div>
                  <app-diff-view [diff]="body(h)" [path]="c.path" />
                </div>
              } @else {
                <div
                  class="hunk"
                  role="group"
                  [attr.aria-label]="'files.hunk-reverted-label' | t: { range: it.key }"
                >
                  <div class="head">
                    <span class="state">{{ 'files.hunk-reverted' | t }}</span>
                  </div>
                </div>
              }
            }
          } @else if (c.diff) {
            <app-diff-view [diff]="c.diff" [path]="c.path" />
          } @else {
            <p class="none">
              {{ (c.status === 'unchanged' ? 'files.same-as-before' : 'files.binary') | t }}
            </p>
          }
        }
      }
    </div>
    @if (error(); as e) {
      <p class="err" role="alert">{{ e }}</p>
    }
    @if (copied(); as path) {
      <p class="copied" role="status">{{ 'files.copy-kept' | t: { path } }}</p>
    }
  `,
  styles: `
    :host {
      display: block;
      margin: 8px 0 4px;
      --diff-radius: 0;
      --diff-max-height: 360px;
    }
    .files {
      border: 1px solid var(--border);
      border-radius: 8px;
      overflow: hidden;
    }
    .row {
      display: flex;
      align-items: center;
      background: var(--bg-panel);
      border-top: 1px solid var(--border);
      padding-right: 8px;
    }
    .row:first-child {
      border-top: 0;
    }
    .file {
      display: flex;
      align-items: center;
      gap: 10px;
      flex: 1;
      min-width: 0;
      padding: 7px 12px;
      font: inherit;
      font-size: 12px;
      text-align: left;
      color: var(--text-primary);
      background: none;
      border: 0;
      cursor: pointer;
      &:hover {
        background: var(--bg-raised);
      }
      &:focus-visible {
        outline: 2px solid var(--accent);
        outline-offset: -2px;
      }
    }
    .chevron {
      color: var(--text-muted);
    }
    .badge {
      padding: 1px 6px;
      border-radius: 4px;
      font-size: 11px;
      color: var(--warning);
      background: var(--warning-soft);
    }
    .badge.created {
      color: var(--accent);
      background: var(--accent-soft);
    }
    .badge.deleted {
      color: var(--danger);
      background: color-mix(in srgb, var(--danger) 14%, transparent);
    }
    .badge.unchanged {
      color: var(--text-muted);
      background: var(--bg-raised);
    }
    .path {
      display: flex;
      flex: 1;
      min-width: 0;
      white-space: nowrap;
      font-family: var(--font-code);
    }
    /* A long path loses its folder first: the file name is what tells the rows apart. */
    .dir,
    .name {
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .dir {
      flex: 0 1 auto;
      min-width: 0;
      color: var(--text-muted);
    }
    .name {
      flex: 0 0 auto;
      max-width: 100%;
    }
    .add,
    .del,
    .range {
      font-family: var(--font-code);
    }
    .add {
      color: var(--ok);
    }
    .del {
      color: var(--danger);
    }
    .hunk {
      background: var(--code-bg);
      border-top: 1px solid var(--border);
    }
    .head {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 5px 12px;
      font-size: 12px;
    }
    .range {
      flex: 1;
      color: var(--text-muted);
    }
    .act {
      padding: 2px 8px;
      font: inherit;
      font-size: 12px;
      color: var(--text-secondary);
      background: none;
      border: 1px solid var(--border);
      border-radius: 6px;
      cursor: pointer;
      &:hover:not(:disabled) {
        color: var(--text-primary);
        background: var(--bg-raised);
      }
      &:disabled {
        opacity: 0.55;
        cursor: default;
      }
    }
    .keep {
      color: #fff;
      background: var(--accent-solid);
      border-color: transparent;
    }
    .keep:hover:not(:disabled) {
      color: #fff;
      background: var(--accent-solid);
      filter: brightness(1.1);
    }
    .state {
      color: var(--text-muted);
    }
    .state.ok {
      color: var(--ok);
    }
    .kept app-diff-view {
      opacity: 0.6;
    }
    .none {
      margin: 0;
      padding: 8px 12px;
      font-size: 12px;
      color: var(--text-muted);
      background: var(--code-bg);
    }
    .err {
      margin: 6px 0 0;
      font-size: 12px;
      color: var(--danger);
    }
    .copied {
      margin: 6px 0 0;
      font-size: 12px;
      color: var(--text-muted);
      overflow-wrap: anywhere;
    }
    .badge.later {
      color: var(--warning);
    }
    .later-note {
      padding: 6px 12px;
      font-size: 12px;
      color: var(--warning);
      border-top: 1px solid var(--border);
    }
    .later-note summary {
      cursor: pointer;
      color: var(--text-muted);
      margin-top: 4px;
    }
  `,
})
export class FileChangesComponent {
  readonly changes = input.required<FileChange[]>();
  /** Reverts one hunk; resolves with the file's changes now. Without it there is no „Cofnij”. */
  readonly revertHunk =
    input<(path: string, header: string, force: boolean) => Promise<FileChange>>();
  /** Reverts a whole file; resolves with its changes now. */
  readonly revertFile = input<(path: string, force: boolean) => Promise<FileChange>>();

  /** The list on screen: the input, then files updated by reverts. */
  readonly files = linkedSignal(() => this.changes());
  /** Kept hunks (`path|-a,b`). */
  readonly kept = signal<ReadonlySet<string>>(new Set());
  /** Reverted hunks per file, shown in their place. */
  readonly reverted = signal<ReadonlyMap<string, readonly Item[]>>(new Map());
  readonly busy = signal(false);
  readonly error = signal<string | null>(null);
  /** Where the current content was kept before a forced undo wrote over it. */
  readonly copied = signal<string | null>(null);
  /** Expanded rows; the first file starts open. */
  private readonly open = signal<ReadonlySet<number>>(new Set([0]));
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  isOpen(i: number): boolean {
    return this.open().has(i);
  }

  toggle(i: number): void {
    this.open.update((s) => {
      const next = new Set(s);
      if (!next.delete(i)) next.add(i);
      return next;
    });
  }

  fileName(path: string): string {
    return path.slice(this.folder(path).length);
  }

  /** The path up to and including its last separator. */
  folder(path: string): string {
    return path.slice(0, Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
  }

  /**
   * The file changed after the reply (or its state is not known, a record of an older version):
   * undoing would take that work too, so the buttons say so and pass `force`.
   */
  later(c: FileChange): boolean {
    return c.since === 'later' || c.since === 'unknown';
  }

  label(status: string): string {
    return STATUS.includes(status) ? t(`files.status-${status}`) : status;
  }

  /** Hunks on screen and reverted ones in their place, top to bottom. */
  items(c: FileChange): Item[] {
    const live = c.hunks.map((h) => ({ ...oldSide(h.header), hunk: h }));
    return [...live, ...(this.reverted().get(c.path) ?? [])].sort((a, b) => a.start - b.start);
  }

  /** The hunk's lines without its `@@` line (shown in the hunk's head). */
  body(h: DiffHunk): string {
    return h.diff.slice(h.diff.indexOf('\n') + 1);
  }

  keep(key: string): void {
    this.kept.update((s) => new Set(s).add(key));
  }

  async undoHunk(c: FileChange, h: DiffHunk, key: string): Promise<void> {
    const revert = this.revertHunk();
    if (!revert) return;
    const next = this.items(c).find((it) => it.hunk && it.start > oldSide(h.header).start);
    const done = await this.run(() => revert(c.path, h.header, this.later(c)), c.path);
    if (!done) return;
    const marker: Item = { ...oldSide(h.header), key, hunk: null };
    this.reverted.update((m) => new Map(m).set(c.path, [...(m.get(c.path) ?? []), marker]));
    // Keyboard focus goes on to the next hunk of the file (or back to the file's row).
    setTimeout(() => {
      const target = next
        ? this.host.nativeElement.querySelector<HTMLElement>(
            `[data-hunk="${CSS.escape(c.path + '|' + next.key)}"] button`,
          )
        : null;
      (target ?? this.rowOf(c.path))?.focus();
    });
  }

  async undoFile(c: FileChange): Promise<void> {
    const revert = this.revertFile();
    if (!revert) return;
    if (await this.run(() => revert(c.path, this.later(c)), c.path)) {
      this.reverted.update((m) => new Map(m).set(c.path, []));
      setTimeout(() => this.rowOf(c.path)?.focus());
    }
  }

  private rowOf(path: string): HTMLElement | null {
    const i = this.files().findIndex((f) => f.path === path);
    return this.host.nativeElement.querySelectorAll<HTMLElement>('.file')[i] ?? null;
  }

  /** Runs a revert and puts the file's new state in the list; false on an error (shown). */
  private async run(call: () => Promise<FileChange>, path: string): Promise<boolean> {
    this.busy.set(true);
    this.error.set(null);
    try {
      const now = await call();
      if (now.copy) this.copied.set(now.copy);
      this.files.update((list) => list.map((f) => (f.path === path ? now : f)));
      return true;
    } catch (e) {
      this.error.set(String(e));
      return false;
    } finally {
      this.busy.set(false);
    }
  }
}
