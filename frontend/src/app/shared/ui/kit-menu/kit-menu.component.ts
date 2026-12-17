import { Component, computed, ElementRef, input, output, signal, viewChild } from '@angular/core';
import type { KitItem, KitKind } from '../../../core/types';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

const KINDS: { kind: KitKind; label: string }[] = [
  { kind: 'rule', label: 'kit.rules' },
  { kind: 'skill', label: 'kit.skills' },
  { kind: 'command', label: 'kit.commands' },
  { kind: 'agent', label: 'kit.agents' },
];

/**
 * The project's `.agents` folder: a composer chip ".agents enabled/all" and a panel with a switch for
 * each file. The parent loads the list, saves the switches and opens the folder.
 */
@Component({
  selector: 'app-kit-menu',
  imports: [TranslatePipe],
  host: { '(keydown.escape)': 'close($event)' },
  template: `
    <button
      #chip
      type="button"
      class="web-chip kit-chip"
      aria-haspopup="dialog"
      [attr.aria-expanded]="open()"
      [attr.aria-label]="'kit.chip-label' | t: { on: enabled(), all: items().length }"
      [title]="'kit.chip-label' | t: { on: enabled(), all: items().length }"
      (click)="toggle()"
    >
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
        <path d="M12 7v14" />
        <path
          d="M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z"
        />
      </svg>
      <span class="chip-label">.agents</span>
      @if (items().length) {
        <span>{{ enabled() }}/{{ items().length }}</span>
      }
    </button>
    @if (open()) {
      <div class="backdrop" (click)="setOpen(false)"></div>
      <div class="panel" role="dialog" [attr.aria-label]="'kit.title' | t">
        <div class="body">
          @for (g of groups(); track g.kind) {
            <div role="group" [attr.aria-label]="g.label | t">
              <span class="kind" aria-hidden="true">{{ g.label | t }}</span>
              @for (i of g.items; track i.path) {
                <div class="entry">
                  <div class="text" [title]="i.path">
                    <span class="name">{{ i.name }}</span>
                    @if (i.description) {
                      <span class="about">{{ i.description }}</span>
                    }
                  </div>
                  <button
                    type="button"
                    class="toggle-control"
                    role="switch"
                    [class.on]="i.enabled"
                    [attr.aria-checked]="i.enabled"
                    [attr.aria-label]="i.name"
                    (click)="toggled.emit(i)"
                  ></button>
                </div>
              }
            </div>
          } @empty {
            <p class="about-kit">{{ 'kit.empty' | t }}</p>
          }
        </div>
        <button type="button" class="btn-ghost" (click)="openFolder.emit()">
          {{ (items().length ? 'kit.open' : 'kit.create') | t }}
        </button>
      </div>
    }
  `,
  styles: `
    :host {
      position: relative;
      display: inline-flex;
    }
    .kit-chip {
      gap: 6px;
    }
    .backdrop {
      position: fixed;
      inset: 0;
      z-index: 29;
    }
    .panel {
      position: absolute;
      bottom: calc(100% + 6px);
      left: 0;
      z-index: 30;
      width: min(380px, calc(100vw - 48px));
      padding: 8px;
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: 10px;
      box-shadow: var(--shadow);
    }
    .body {
      max-height: 320px;
      margin-bottom: 8px;
      overflow-y: auto;
    }
    .kind {
      display: block;
      padding: 6px 8px 2px;
      font-size: 11px;
      font-weight: 600;
      color: var(--text-muted);
    }
    .entry {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 6px 8px;
    }
    .text {
      flex: 1;
      min-width: 0;
    }
    .name,
    .about {
      display: block;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .name {
      font-size: 13px;
      color: var(--text-primary);
    }
    .about {
      font-size: 11.5px;
      color: var(--text-muted);
    }
    .about-kit {
      margin: 0;
      padding: 6px 8px;
      font-size: 12.5px;
      line-height: 1.5;
      white-space: pre-line;
      color: var(--text-secondary);
    }
  `,
})
export class KitMenuComponent {
  readonly items = input<KitItem[]>([]);
  /** The file whose switch was clicked. */
  readonly toggled = output<KitItem>();
  readonly openFolder = output<void>();
  /** The panel opened (the parent reads the folder again). */
  readonly opened = output<void>();

  readonly open = signal(false);
  readonly enabled = computed(() => this.items().filter((i) => i.enabled).length);
  readonly groups = computed(() =>
    KINDS.map((k) => ({ ...k, items: this.items().filter((i) => i.kind === k.kind) })).filter(
      (g) => g.items.length,
    ),
  );
  private readonly chip = viewChild.required<ElementRef<HTMLButtonElement>>('chip');

  toggle(): void {
    this.setOpen(!this.open());
  }

  setOpen(open: boolean): void {
    this.open.set(open);
    if (open) this.opened.emit();
  }

  /** Esc closes the panel only (not the reply in the chat). */
  close(event: Event): void {
    if (!this.open()) return;
    event.stopPropagation();
    this.setOpen(false);
    this.chip().nativeElement.focus();
  }
}
