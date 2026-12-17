import {
  afterNextRender,
  Component,
  ElementRef,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import type { MenuEntry, MenuItem } from '../../../core/context-menu';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/** Smallest distance from the window's edges. */
const EDGE = 8;

/**
 * The right-click menu at a point of the window, kept inside it. ↑ ↓ Home End move, Enter picks,
 * Esc, Tab or a click outside closes. `closed` carries the picked item.
 */
@Component({
  selector: 'app-context-menu',
  imports: [TranslatePipe],
  host: { '(window:blur)': 'closed.emit(undefined)', '(window:resize)': 'closed.emit(undefined)' },
  template: `
    <div
      class="backdrop"
      (pointerdown)="closed.emit(undefined)"
      (wheel)="closed.emit(undefined)"
      (contextmenu)="$event.preventDefault()"
    ></div>
    <div
      class="menu"
      role="menu"
      tabindex="-1"
      [attr.aria-label]="'menu.title' | t"
      [style.left.px]="at().x"
      [style.top.px]="at().y"
      (keydown)="onKey($event)"
      (contextmenu)="$event.preventDefault()"
    >
      @for (e of entries(); track $index) {
        @if (e) {
          <button
            type="button"
            role="menuitem"
            tabindex="-1"
            class="entry"
            [class.danger]="e.danger"
            [attr.aria-disabled]="e.disabled || null"
            (click)="pick(e)"
            (pointerenter)="focus($event)"
          >
            <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
              <path [attr.d]="e.icon ?? ''" />
            </svg>
            <span class="label">{{ e.label }}</span>
            @if (e.hint) {
              <span class="hint" aria-hidden="true">{{ e.hint }}</span>
            }
          </button>
        } @else {
          <div class="sep" role="separator"></div>
        }
      }
    </div>
  `,
  styles: `
    .backdrop {
      position: fixed;
      inset: 0;
      z-index: 1200;
    }
    .menu {
      position: fixed;
      z-index: 1201;
      min-width: 210px;
      max-width: min(340px, calc(100vw - 16px));
      max-height: calc(100vh - 16px);
      padding: 5px;
      overflow-y: auto;
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: 10px;
      box-shadow: var(--shadow);
      outline: none;
    }
    .entry {
      display: flex;
      align-items: center;
      gap: 10px;
      width: 100%;
      padding: 7px 9px;
      font: inherit;
      font-size: 13px;
      text-align: left;
      color: var(--text-primary);
      background: none;
      border: 0;
      border-radius: 6px;
      cursor: pointer;
    }
    .entry:focus {
      background: var(--bg-raised);
      outline: none;
    }
    .entry:focus-visible {
      outline: 2px solid var(--accent);
      outline-offset: -2px;
    }
    .entry.danger {
      color: var(--danger);
    }
    .entry[aria-disabled] {
      opacity: 0.45;
      cursor: default;
    }
    svg {
      flex: none;
      fill: none;
      stroke: currentColor;
      stroke-width: 2;
      stroke-linecap: round;
      stroke-linejoin: round;
      opacity: 0.75;
    }
    .label {
      flex: 1;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .hint {
      padding-left: 12px;
      font-size: 11.5px;
      color: var(--text-muted);
    }
    .sep {
      height: 1px;
      margin: 5px 4px;
      background: var(--border);
    }
  `,
})
export class ContextMenuComponent {
  readonly x = input(0);
  readonly y = input(0);
  readonly entries = input<MenuEntry[]>([]);
  readonly closed = output<MenuItem | undefined>();

  /** Where the menu stands: at the pointer, moved so that all of it is in the window. */
  readonly at = signal({ x: 0, y: 0 });
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  constructor() {
    afterNextRender(() => {
      const menu = this.host.nativeElement.querySelector<HTMLElement>('.menu')!;
      const { width, height } = menu.getBoundingClientRect();
      const fit = (from: number, size: number, room: number) =>
        Math.max(
          EDGE,
          from + size + EDGE > room ? Math.min(from - size, room - size - EDGE) : from,
        );
      this.at.set({
        x: fit(this.x(), width, window.innerWidth),
        y: fit(this.y(), height, window.innerHeight),
      });
      menu.focus({ preventScroll: true });
    });
  }

  pick(entry: MenuItem): void {
    if (!entry.disabled) this.closed.emit(entry);
  }

  focus(event: Event): void {
    (event.currentTarget as HTMLElement).focus({ preventScroll: true });
  }

  onKey(event: KeyboardEvent): void {
    // Esc stops here: it must not stop the reply or close a window under the menu.
    event.stopPropagation();
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      this.closed.emit(undefined);
      return;
    }
    const items = Array.from(
      this.host.nativeElement.querySelectorAll<HTMLElement>('[role=menuitem]'),
    );
    const i = items.indexOf(document.activeElement as HTMLElement);
    const to: Record<string, number> = {
      ArrowDown: (i + 1) % items.length,
      ArrowUp: i < 0 ? items.length - 1 : (i - 1 + items.length) % items.length,
      Home: 0,
      End: items.length - 1,
    };
    const next = to[event.key];
    if (next === undefined) return;
    event.preventDefault();
    items[next].focus();
  }
}
