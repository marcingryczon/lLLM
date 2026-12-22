import { Component, computed, ElementRef, input, output, signal, viewChild } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { t } from '../../../core/i18n/i18n';

export interface ToolSwitch {
  id: string;
  name: string;
  on: boolean;
}

/**
 * The button next to "attach": which MCP servers and which groups of built-in tools this chat
 * gets. Every switched-on tool is part of each request, so switching off makes the prompt shorter.
 */
@Component({
  selector: 'app-tools-menu',
  imports: [TranslatePipe],
  host: { class: 'pop-host', '(keydown.escape)': 'close($event)' },
  template: `
    @if (mcp().length || tools().length) {
      <button
        #chip
        type="button"
        class="tools-chip"
        aria-haspopup="dialog"
        [attr.aria-expanded]="open()"
        [attr.aria-label]="label()"
        [title]="label()"
        (click)="open.set(!open())"
      >
        <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
          <path d="M9 2v6M15 2v6M6 8h12v3a6 6 0 0 1-12 0zM12 17v5" />
        </svg>
        <span>{{ short() }}</span>
      </button>
    }
    @if (open()) {
      <div class="pop-backdrop" (click)="open.set(false)"></div>
      <div class="pop-panel" role="dialog" [attr.aria-label]="'tools.title' | t">
        @if (mcp().length) {
          <span class="pop-head" aria-hidden="true">{{ 'mode.mcp' | t }}</span>
          <div role="group" [attr.aria-label]="'mode.mcp' | t">
            @for (s of mcp(); track s.id) {
              <div class="pop-switch">
                <span aria-hidden="true">{{ s.name }}</span>
                <button
                  type="button"
                  role="switch"
                  class="toggle-control"
                  [class.on]="s.on"
                  [attr.aria-checked]="s.on"
                  [attr.aria-label]="s.name"
                  (click)="mcpToggled.emit(s.id)"
                ></button>
              </div>
            }
          </div>
          <button type="button" class="link-btn" (click)="leave(); manageMcp.emit()">
            {{ 'mode.mcp-manage' | t }}
          </button>
        }
        @if (mcp().length && tools().length) {
          <div class="effort-sep" role="separator"></div>
        }
        @if (tools().length) {
          <span class="pop-head" aria-hidden="true">{{ 'tools.builtin' | t }}</span>
          <div role="group" [attr.aria-label]="'tools.builtin' | t">
            @for (g of tools(); track g.id) {
              <div class="pop-switch">
                <span aria-hidden="true">{{ g.name }}</span>
                <button
                  type="button"
                  role="switch"
                  class="toggle-control"
                  [class.on]="g.on"
                  [attr.aria-checked]="g.on"
                  [attr.aria-label]="g.name"
                  (click)="toolToggled.emit(g.id)"
                ></button>
              </div>
            }
          </div>
        }
        <p class="pop-hint">{{ 'tools.hint' | t }}</p>
      </div>
    }
  `,
  styles: `
    .tools-chip {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      height: 30px;
      padding: 0 8px;
      font: inherit;
      font-size: 12px;
      color: var(--text-secondary);
      background: none;
      border: 0;
      border-radius: var(--radius);
      cursor: pointer;
    }
    .tools-chip:hover,
    .tools-chip[aria-expanded='true'] {
      color: var(--text-primary);
      background: var(--bg-raised);
    }
    svg {
      flex: none;
      fill: none;
      stroke: currentColor;
      stroke-width: 2;
      stroke-linecap: round;
      stroke-linejoin: round;
    }
  `,
})
export class ToolsMenuComponent {
  /** The saved MCP servers with their state in this chat (empty = no section). */
  readonly mcp = input<ToolSwitch[]>([]);
  /** Groups of built-in tools that this chat could get. */
  readonly tools = input<ToolSwitch[]>([]);

  readonly mcpToggled = output<string>();
  readonly toolToggled = output<string>();
  readonly manageMcp = output<void>();

  readonly open = signal(false);
  private readonly chip = viewChild<ElementRef<HTMLButtonElement>>('chip');

  private readonly mcpOn = computed(() => this.mcp().filter((s) => s.on).length);
  readonly short = computed(() =>
    this.mcp().length ? `MCP ${this.mcpOn()}/${this.mcp().length}` : t('tools.button'),
  );
  /** The button's full words: how many servers are on and what is switched off. */
  readonly label = computed(() => {
    const off = this.tools()
      .filter((g) => !g.on)
      .map((g) => g.name)
      .join(', ');
    const parts = [
      this.mcp().length
        ? t('mode.mcp-is', {
            value: t('mode.mcp-count', { on: this.mcpOn(), total: this.mcp().length }),
          })
        : '',
      off ? t('tools.off', { names: off }) : '',
    ];
    return [t('tools.title'), ...parts].filter(Boolean).join(' · ');
  });

  leave(): void {
    this.open.set(false);
    this.chip()?.nativeElement.focus();
  }

  /** Esc closes the panel only (not the reply in the chat). */
  close(event: Event): void {
    if (!this.open()) return;
    event.stopPropagation();
    this.leave();
  }
}
