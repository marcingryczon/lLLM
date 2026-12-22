import { Component, computed, input, output, signal } from '@angular/core';
import type { ToolDecision } from '../../../core/types';
import { DiffViewComponent } from '../diff-view/diff-view.component';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { currentLanguage, t } from '../../../core/i18n/i18n';

export type ToolCallStatus = 'pending' | 'running' | 'done' | 'error';

/** Tools whose session grant covers a folder (`approval::grant_scope`). */
const FOLDER_TOOLS = ['read_file', 'list_directory', 'search_files', 'write_file', 'edit_file'];

/** Computer control (`desktop.rs`): a session grant covers one program, never a saved rule. */
const DESKTOP_TOOLS = [
  'list_windows',
  'focus_window',
  'screenshot',
  'ui_elements',
  'click',
  'type_text',
  'press_keys',
  'scroll',
];

const PREVIEW_LINES = 6;
const PREVIEW_CHARS = 600;

/** `ToolCallCard` from the v2 mockups: waiting for approval, running, done or failed. */
@Component({
  selector: 'app-tool-call-card',
  imports: [TranslatePipe, DiffViewComponent],
  template: `
    <div class="card {{ status() }}" [class.mcp]="compact()">
      @if (compact(); as call) {
        <button
          type="button"
          class="header line-toggle"
          [attr.aria-expanded]="open()"
          (click)="open.set(!open())"
        >
          <svg class="turn" viewBox="0 0 24 24" width="12" height="12" aria-hidden="true">
            <path d="m9 6 6 6-6 6" />
          </svg>
          <span class="tag">MCP</span>
          <span class="name">{{ call.server }} · {{ call.tool }}</span>
          <span class="args"></span>
          <span class="status">{{ statusLabel() }}</span>
        </button>
        @if (open() && args()) {
          <pre class="output call-args">{{ args() }}</pre>
        }
      } @else {
        <div class="header">
          <svg
            class="icon"
            viewBox="0 0 24 24"
            width="14"
            height="14"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path
              d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"
            />
          </svg>
          <span class="name">{{ name() }}</span>
          <span class="args" [title]="args()">{{ args() }}</span>
          <span class="status">{{ statusLabel() }}</span>
        </div>
      }
      @if (status() === 'pending') {
        <div class="approval">
          <p class="reason">{{ reason() }}</p>
          @if (diff(); as d) {
            <app-diff-view class="diff" [diff]="d" [path]="path()" />
          }
          <div class="actions">
            @if (narrowLabel() || toolLabel()) {
              <label class="remember">
                {{ 'tool.this-session' | t }}
                <select
                  class="scope"
                  [value]="remember()"
                  (change)="remember.set($any($event.target).value)"
                >
                  <option value="ask">{{ 'tool.ask-each-time' | t }}</option>
                  @if (narrowLabel(); as n) {
                    <option value="narrow">{{ n }}</option>
                  }
                  @if (toolLabel(); as all) {
                    <option value="tool">{{ all }}</option>
                  }
                </select>
              </label>
            }
            <button type="button" class="btn-ghost" (click)="decide.emit('deny')">
              {{ 'tool.deny' | t }}
            </button>
            @if (!desktop()) {
              <button
                type="button"
                class="btn-ghost"
                (click)="decide.emit('allowAlways')"
                [title]="'tool.allow-always-tip' | t"
              >
                {{ 'tool.allow-always' | t }}
              </button>
            }
            <button type="button" class="btn-primary" (click)="decide.emit(decision())">
              {{ 'tool.allow' | t }}
            </button>
          </div>
        </div>
      }
      @if (shownOutput(); as out) {
        <pre class="output">{{ expanded() ? out : preview() }}</pre>
        @if (truncated()) {
          <button type="button" class="more" (click)="expanded.set(!expanded())">
            {{ expanded() ? ('tool.collapse' | t) : ('tool.show-all' | t: { size: size() }) }}
          </button>
        }
      }
    </div>
  `,
  styles: `
    :host {
      display: block;
      margin: 6px 0;
    }
    .card {
      border: 1px solid var(--border);
      border-radius: var(--radius);
      background: var(--bg-panel);
      overflow: hidden;
    }
    .card.error {
      border-color: color-mix(in srgb, var(--danger) 45%, transparent);
    }
    .card.pending {
      border-color: var(--warning-border);
      background: var(--warning-soft);
    }
    .pending .status {
      color: var(--warning);
    }
    .approval {
      padding: 0 12px 12px;
    }
    .reason {
      margin: 0 0 10px;
      font-size: 13px;
      color: var(--text-secondary);
      line-height: 1.45;
    }
    .actions {
      display: flex;
      align-items: center;
      gap: 8px;
    }
    .remember {
      flex: 1;
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
      color: var(--text-secondary);
    }
    .scope {
      font: inherit;
      color: var(--text-primary);
      background: var(--bg-input);
      border: 1px solid var(--border);
      border-radius: 6px;
      padding: 3px 6px;
    }
    .actions button {
      padding: 5px 12px;
    }
    .header {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 8px 12px;
      font-size: 12px;
    }
    :host(:has(.card.mcp)) {
      margin: 2px 0;
    }
    .line-toggle {
      width: 100%;
      font: inherit;
      font-size: 12px;
      text-align: left;
      color: inherit;
      background: none;
      border: 0;
      cursor: pointer;
    }
    .line-toggle:focus-visible {
      outline-offset: -2px;
    }
    .card.mcp .header {
      padding: 4px 10px;
    }
    .turn {
      flex: none;
      fill: none;
      stroke: currentColor;
      stroke-width: 2;
      color: var(--text-muted);
    }
    .line-toggle[aria-expanded='true'] .turn {
      transform: rotate(90deg);
    }
    .tag {
      flex: none;
      color: var(--text-muted);
      font-weight: 600;
    }
    .error .call-args {
      color: var(--text-secondary);
    }
    .icon {
      flex: none;
      color: var(--text-secondary);
    }
    .name {
      font-family: var(--font-code);
      font-weight: 600;
      color: var(--text-primary);
    }
    .args {
      flex: 1;
      min-width: 0;
      font-family: var(--font-code);
      color: var(--text-muted);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .status {
      flex: none;
      color: var(--text-muted);
    }
    .done .status {
      color: var(--ok);
    }
    .error .status {
      color: var(--danger);
    }
    .output {
      margin: 0;
      padding: 8px 12px;
      max-height: 320px;
      overflow: auto;
      border-top: 1px solid var(--border);
      background: var(--code-bg);
      color: var(--text-secondary);
      font: 12px/1.5 var(--font-code);
      white-space: pre-wrap;
      word-break: break-word;
    }
    .error .output {
      color: var(--danger);
    }
    .diff {
      margin: 0 0 10px;
    }
    .more {
      margin: 0 12px 8px;
      padding: 0;
      font: inherit;
      font-size: 12px;
      color: var(--accent);
      background: none;
      border: 0;
      cursor: pointer;
    }
  `,
})
export class ToolCallCardComponent {
  readonly name = input.required<string>();
  /** Raw JSON arguments from the model. */
  readonly args = input('');
  /** The file an edit is about (from the arguments' JSON, for the colors of the diff). */
  protected readonly path = computed(
    () => /"path"\s*:\s*"((?:\\.|[^"\\])*)"/.exec(this.args())?.[1] ?? '',
  );
  readonly status = input.required<ToolCallStatus>();
  readonly output = input<string | null>(null);
  readonly durationMs = input<number | null>(null);
  /** Why approval is needed (`pending`). */
  readonly reason = input<string | null>(null);
  /** Unified diff of a file change waiting for approval (`pending`). */
  readonly diff = input<string | null>(null);
  /** The user's answer (`pending`). */
  readonly decide = output<ToolDecision>();
  /** "W tej sesji": ask again, the same scope (command / folder), or the whole tool. */
  readonly remember = signal<'ask' | 'narrow' | 'tool'>('ask');
  /** The narrower scope of `approval::grant_scope`, when the tool has one. */
  readonly narrowLabel = computed(() => {
    const n = this.name();
    if (this.desktop()) {
      const app = this.program();
      return app ? t('tool.scope-program', { app }) : null;
    }
    if (n === 'run_command' || n === 'start_process') return t('tool.scope-command');
    if (n.startsWith('git_')) return t('tool.scope-repo');
    return FOLDER_TOOLS.includes(n) ? t('tool.scope-folder') : null;
  });
  /** The tool-wide scope ("every call of this tool"). */
  readonly toolLabel = computed(() => {
    const n = this.name();
    if (this.desktop()) return null; // never every program on the computer
    if (n === 'run_command') return t('tool.all-commands');
    if (n === 'start_process') return t('tool.all-processes');
    return t('tool.all-calls', { tool: n });
  });
  /** A computer-control tool (`desktop.rs`). */
  readonly desktop = computed(() => DESKTOP_TOOLS.includes(this.name()));
  /** The program a desktop call concerns (`_app`, added by the approval gate). */
  readonly program = computed(() => {
    try {
      const app = (JSON.parse(this.args() || '{}') as { _app?: unknown })._app;
      return typeof app === 'string' ? app : null;
    } catch {
      return null;
    }
  });
  readonly decision = computed<ToolDecision>(() => {
    const r = this.remember();
    return r === 'tool' ? 'allowSessionTool' : r === 'narrow' ? 'allowSession' : 'allow';
  });

  readonly expanded = signal(false);

  /**
   * An MCP call (`mcp__server__tool`) is one quiet line saying which tool was used; the rest
   * unfolds on demand. A request for approval keeps the whole card.
   */
  readonly compact = computed(() => {
    const call = /^mcp__(.+?)__(.+)$/.exec(this.name());
    return call && this.status() !== 'pending' ? { server: call[1], tool: call[2] } : null;
  });
  /** The unfolded state of a compact line. */
  readonly open = signal(false);
  /** An error shows without unfolding. */
  readonly shownOutput = computed(() =>
    this.compact() && !this.open() && this.status() !== 'error' ? null : this.output(),
  );

  readonly statusLabel = computed(() => {
    switch (this.status()) {
      case 'pending':
        return t('tool.pending');
      case 'running':
        return t('tool.running');
      case 'error':
        return t('tool.error');
      default: {
        const ms = this.durationMs();
        return ms == null ? t('tool.done') : t('tool.done-in', { ms });
      }
    }
  });

  readonly preview = computed(() => {
    const out = this.output() ?? '';
    const lines = out.split('\n').slice(0, PREVIEW_LINES).join('\n');
    return lines.length > PREVIEW_CHARS ? lines.slice(0, PREVIEW_CHARS) + '…' : lines;
  });

  readonly truncated = computed(() => (this.output() ?? '') !== this.preview());

  readonly size = computed(() => {
    const bytes = new Blob([this.output() ?? '']).size;
    return bytes < 1024
      ? `${bytes} B`
      : `${(bytes / 1024).toLocaleString(currentLanguage(), { maximumFractionDigits: 1 })} kB`;
  });
}
