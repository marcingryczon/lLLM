import { Component, computed, input, output, signal } from '@angular/core';
import type { KitItem, KitKind } from '../../../core/types';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

const KINDS: { kind: KitKind; label: string }[] = [
  { kind: 'rule', label: 'kit.rules' },
  { kind: 'skill', label: 'kit.skills' },
  { kind: 'command', label: 'kit.commands' },
  { kind: 'agent', label: 'kit.agents' },
];

/**
 * The project's `.agents` folder: a section of the folders panel that unfolds into a list with a
 * switch for each file. The parent loads the list, saves the switches and opens the folder.
 */
@Component({
  selector: 'app-kit-menu',
  imports: [TranslatePipe],
  template: `
    <button
      type="button"
      class="pop-pick"
      [attr.aria-expanded]="open()"
      [attr.aria-label]="'kit.chip-label' | t: { on: enabled(), all: items().length }"
      (click)="toggle()"
    >
      <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
        <path
          d="M12 7v14M3 18a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h5a4 4 0 0 1 4 4 4 4 0 0 1 4-4h5a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1h-6a3 3 0 0 0-3 3 3 3 0 0 0-3-3z"
        />
      </svg>
      <span>.agents</span>
      <span class="pop-value">{{ items().length ? enabled() + '/' + items().length : '' }}</span>
      <svg class="pop-turn" viewBox="0 0 24 24" width="12" height="12" aria-hidden="true">
        <path d="m6 9 6 6 6-6" />
      </svg>
    </button>
    @if (open()) {
      <div class="panel" role="group" [attr.aria-label]="'kit.title' | t">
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
    .panel {
      padding: 0 0 4px 22px;
    }
    .body {
      max-height: 240px;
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
  toggle(): void {
    this.open.update((open) => !open);
    if (this.open()) this.opened.emit();
  }
}
