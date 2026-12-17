import {
  Component,
  computed,
  DestroyRef,
  ElementRef,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { folderName } from '../../../core/app-state';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { t } from '../../../core/i18n/i18n';

/** How long a copy button shows its ✓. */
export const COPIED_FOR = 1500;
export const CHECK_ICON = 'M20 6 9 17l-5-5';
export const COPY_ICON =
  'M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2zM4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2';

/**
 * The folders a chat works in: a composer chip with the project's name ("+n" = more folders) and a
 * panel listing them — open in the file manager or a terminal, copy the name, remove — with
 * "Dodaj folder…" below. Projected content (the `.agents` files) goes under the list. The parent
 * does the work, also the right-click menu (`data-dir`); styles: `.pop-*` in `_popmenu.scss`.
 */
@Component({
  selector: 'app-folders-menu',
  imports: [TranslatePipe],
  host: { class: 'pop-host', '(keydown.escape)': 'close($event)' },
  template: `
    <button
      #chip
      type="button"
      class="web-chip folder-chip"
      [class.empty]="!folders().length"
      [attr.data-dir]="folders()[0]"
      aria-haspopup="dialog"
      [attr.aria-expanded]="open()"
      [attr.aria-label]="label()"
      [title]="paths() || ('folders.empty-tip' | t)"
      (click)="setOpen(!open())"
    >
      <svg viewBox="0 0 24 24" width="13" height="13" aria-hidden="true">
        <path
          d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z"
        />
      </svg>
      <span class="chip-name">{{
        folders().length ? name(folders()[0]) : ('folders.chip' | t)
      }}</span>
      @if (folders().length > 1) {
        <span class="chip-more">+{{ folders().length - 1 }}</span>
      }
      <svg class="effort-caret" viewBox="0 0 24 24" width="12" height="12" aria-hidden="true">
        <path d="m6 9 6 6 6-6" />
      </svg>
    </button>
    @if (open()) {
      <div class="pop-backdrop" (click)="setOpen(false)"></div>
      <div class="pop-panel" role="dialog" [attr.aria-label]="'folders.title' | t">
        <div class="pop-head" aria-hidden="true">{{ 'folders.title' | t }}</div>
        @if (folders().length) {
          <ul class="pop-list">
            @for (dir of folders(); track dir; let first = $first) {
              <li class="pop-row" [attr.data-dir]="dir">
                <div class="pop-text" [title]="dir">
                  <span class="pop-name">
                    <span class="pop-label">{{ name(dir) }}</span>
                    @if (first && folders().length > 1) {
                      <span class="pop-tag" [title]="'folders.main-tip' | t">{{
                        'folders.main' | t
                      }}</span>
                    }
                  </span>
                  <span class="pop-path">{{ dir }}</span>
                </div>
                @for (a of actions; track a.id) {
                  <button
                    type="button"
                    class="pop-act"
                    [class.danger]="a.id === 'remove'"
                    [attr.aria-label]="actionLabel(a.id, dir)"
                    [title]="actionLabel(a.id, dir)"
                    (click)="act(a.id, dir)"
                  >
                    <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
                      <path [attr.d]="a.id === 'copy' && copied() === dir ? check : a.icon" />
                    </svg>
                  </button>
                }
              </li>
            }
          </ul>
        } @else {
          <p class="pop-note">{{ 'folders.empty' | t }}</p>
        }
        <ng-content />
        <div class="effort-sep" role="separator"></div>
        <button #addButton type="button" class="effort-item pop-add" (click)="add.emit()">
          <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
            <path d="M12 5v14M5 12h14" />
          </svg>
          {{ 'folders.add' | t }}
        </button>
      </div>
    }
  `,
})
export class FoldersMenuComponent {
  /** Full paths; the first one is the project (relative paths and commands start there). */
  readonly folders = input<string[]>([]);
  readonly add = output<void>();
  readonly remove = output<string>();
  readonly openFolder = output<string>();
  readonly openTerminal = output<string>();
  readonly copyName = output<string>();

  readonly open = signal(false);
  /** The folder whose name was just copied. */
  readonly copied = signal<string | null>(null);
  readonly paths = computed(() => this.folders().join('\n'));
  readonly label = computed(() => {
    const names = this.folders().map(folderName).join(', ');
    return names ? t('folders.chip-label', { names }) : t('folders.title');
  });
  readonly name = folderName;

  readonly check = CHECK_ICON;
  readonly actions = [
    {
      id: 'open',
      icon: 'M15 3h6v6M10 14 21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6',
    },
    { id: 'terminal', icon: 'm4 17 6-6-6-6M12 19h8' },
    { id: 'copy', icon: COPY_ICON },
    { id: 'remove', icon: 'M18 6 6 18M6 6l12 12' },
  ] as const;

  private readonly chip = viewChild.required<ElementRef<HTMLButtonElement>>('chip');
  private readonly addButton = viewChild<ElementRef<HTMLButtonElement>>('addButton');
  private timer?: ReturnType<typeof setTimeout>;

  constructor() {
    inject(DestroyRef).onDestroy(() => clearTimeout(this.timer));
  }

  actionLabel(id: (typeof this.actions)[number]['id'], dir: string): string {
    const name = folderName(dir);
    switch (id) {
      case 'open':
        return t('folders.open', { name });
      case 'terminal':
        return t('folders.terminal', { name });
      case 'copy':
        return this.copied() === dir ? t('chat.copied') : t('folders.copy', { name });
      case 'remove':
        return t('folders.remove', { name });
    }
  }

  act(id: (typeof this.actions)[number]['id'], dir: string): void {
    if (id === 'open') this.openFolder.emit(dir);
    else if (id === 'terminal') this.openTerminal.emit(dir);
    else if (id === 'copy') {
      this.copyName.emit(dir);
      this.copied.set(dir);
      clearTimeout(this.timer);
      this.timer = setTimeout(() => this.copied.set(null), COPIED_FOR);
    } else {
      // The row goes away: keep the keyboard focus in the panel.
      this.addButton()?.nativeElement.focus();
      this.remove.emit(dir);
    }
  }

  setOpen(open: boolean): void {
    this.open.set(open);
  }

  /** Esc closes the panel only (not the reply in the chat). */
  close(event: Event): void {
    if (!this.open()) return;
    event.stopPropagation();
    this.setOpen(false);
    this.chip().nativeElement.focus();
  }
}
