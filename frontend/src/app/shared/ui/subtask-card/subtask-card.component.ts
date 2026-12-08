import { Component, computed, input, output } from '@angular/core';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';
import { fmt } from '../../../core/i18n/i18n';

export type SubtaskStatus = 'running' | 'pending' | 'done' | 'error' | 'cancelled';

/**
 * A `delegate_task` call in the chat that started it (mockup `Czat v18`): the task, how session B
 * is doing, and the way to it. Approvals happen in B's own pane — this card only leads there.
 */
@Component({
  selector: 'app-subtask-card',
  imports: [TranslatePipe],
  template: `
    <div
      class="card {{ status() }}"
      role="group"
      [attr.aria-label]="'subtask.title' | t: { title: title() }"
    >
      <div class="head">
        <svg
          class="icon"
          viewBox="0 0 24 24"
          width="15"
          height="15"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path d="M6 3v12" />
          <path d="M18 15v6" />
          <path d="M15 18h6" />
          <circle cx="18" cy="6" r="3" />
          <circle cx="6" cy="18" r="3" />
          <path d="M18 9a9 9 0 0 1-9 9" />
        </svg>
        <span class="title">{{ 'subtask.title' | t: { title: title() } }}</span>
        <span class="badge" role="status">{{ label() }}</span>
      </div>
      @if (task()) {
        <p class="line">
          {{ 'subtask.task' | t: { task: task() } }}
          {{ (write() ? 'subtask.may-write' : 'subtask.read-only') | t }}
        </p>
      }
      @switch (status()) {
        @case ('running') {
          @if (tool(); as t) {
            <p class="line muted">{{ 'subtask.last' | t: { tool: t } }}</p>
          }
          <div class="actions">
            @if (canOpen()) {
              <button type="button" class="btn-ghost small" (click)="open.emit()">
                {{ 'subtask.open-beside' | t }}
              </button>
            }
            <button
              type="button"
              class="btn-ghost small"
              [attr.aria-label]="'subtask.stop-label' | t"
              (click)="stop.emit()"
            >
              {{ 'procs.stop' | t }}
            </button>
          </div>
        }
        @case ('pending') {
          <p class="line warn">
            {{ 'subtask.wants' | t: { tool: tool() ?? ('subtask.a-tool' | t) } }}
          </p>
          @if (canOpen()) {
            <div class="actions">
              <button type="button" class="btn-primary small" (click)="open.emit()">
                {{ 'subtask.open-decide' | t }}
              </button>
            </div>
          }
        }
        @default {
          @if (output()) {
            <details>
              <summary>
                {{ 'subtask.result' | t: { count: output().length, chars: chars() } }}
              </summary>
              <div class="result">{{ output() }}</div>
            </details>
          }
          @if (canOpen()) {
            <div class="actions">
              <button type="button" class="btn-ghost small" (click)="open.emit()">
                {{ 'subtask.open-chat' | t }}
              </button>
            </div>
          }
        }
      }
    </div>
  `,
  styles: `
    .card {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 12px;
      background: var(--bg-raised);
      border: 1px solid var(--border);
      border-radius: 8px;
    }
    .head {
      display: flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
    }
    .icon {
      flex-shrink: 0;
      color: var(--accent);
    }
    .title {
      flex: 1;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      font-size: 13px;
      font-weight: 600;
    }
    .badge {
      flex-shrink: 0;
      padding: 2px 8px;
      border-radius: 10px;
      font-size: 11px;
      color: var(--accent);
      background: var(--accent-soft);
    }
    .pending .badge {
      color: var(--warning);
      background: var(--warning-soft);
    }
    .done .badge {
      color: var(--ok);
    }
    .error .badge,
    .cancelled .badge {
      color: var(--danger);
      background: transparent;
      border: 1px solid var(--border);
    }
    .line {
      margin: 0;
      font-size: 12.5px;
      line-height: 1.45;
      color: var(--text-secondary);
      overflow-wrap: anywhere;
    }
    .muted {
      color: var(--text-muted);
    }
    .warn {
      color: var(--warning);
    }
    .actions {
      display: flex;
      gap: 8px;
      flex-wrap: wrap;
    }
    .small {
      height: 28px;
      padding: 0 10px;
      font-size: 12px;
    }
    summary {
      cursor: pointer;
      font-size: 12.5px;
      color: var(--text-secondary);
    }
    .result {
      margin-top: 6px;
      max-height: 240px;
      overflow: auto;
      white-space: pre-wrap;
      font-size: 12.5px;
      color: var(--text-primary);
    }
  `,
})
export class SubtaskCardComponent {
  readonly title = input.required<string>();
  readonly task = input('');
  readonly write = input(false);
  readonly status = input.required<SubtaskStatus>();
  /** The badge: "krok 4 · read_file", "czeka na zgodę", "gotowe"… */
  readonly label = input.required<string>();
  /** The tool B is on (or asks approval for). */
  readonly tool = input<string | null>(null);
  /** B's answer as A got it (tool result). */
  readonly output = input('');
  /** B's session is known (it can be opened). */
  readonly canOpen = input(false);
  readonly chars = computed(() => fmt(this.output().length));
  readonly open = output<void>();
  readonly stop = output<void>();
}
