import { Component, computed, input, signal } from '@angular/core';
import type { PlanItem } from '../../../features/chat/plan';
import { TranslatePipe } from '../../../core/i18n/translate.pipe';

/**
 * The agent's plan above the composer (`Panel · Plan agenta` mockup): progress "n z m" with a bar
 * and the steps; collapsed it shows only the current step.
 */
@Component({
  selector: 'app-plan-panel',
  imports: [TranslatePipe],
  template: `
    <section class="plan" [attr.aria-label]="'plan.label' | t">
      <div class="head">
        <button
          type="button"
          class="plan-toggle"
          [attr.aria-expanded]="!collapsed()"
          (click)="collapsed.set(!collapsed())"
        >
          <svg
            viewBox="0 0 24 24"
            width="12"
            height="12"
            fill="none"
            stroke="currentColor"
            stroke-width="2.4"
            aria-hidden="true"
            [class.closed]="collapsed()"
          >
            <path d="m6 9 6 6 6-6" />
          </svg>
          <strong>{{ 'plan.title' | t }}</strong>
          <span class="count">{{ 'plan.count' | t: { done: done(), total: items().length } }}</span>
        </button>
        <span
          class="bar"
          role="progressbar"
          [attr.aria-label]="'plan.progress' | t"
          aria-valuemin="0"
          [attr.aria-valuenow]="done()"
          [attr.aria-valuemax]="items().length"
        >
          <span class="fill" [style.width.%]="(done() * 100) / items().length"></span>
        </span>
        @if (collapsed()) {
          <span class="now">{{
            current() ? ('plan.now' | t: { step: current()!.text }) : ('plan.finished' | t)
          }}</span>
        }
      </div>
      @if (!collapsed()) {
        <ol>
          @for (i of items(); track $index) {
            <li [class]="i.status" [attr.aria-current]="i.status === 'in_progress' ? 'step' : null">
              @if (i.status === 'done') {
                <svg
                  viewBox="0 0 24 24"
                  width="13"
                  height="13"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="3"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="M20 6 9 17l-5-5" />
                </svg>
              } @else {
                <span class="ring" aria-hidden="true"></span>
              }
              <span class="text">{{ i.text }}</span>
              <span class="sr">({{ 'plan.status-' + i.status | t }})</span>
            </li>
          }
        </ol>
      }
    </section>
  `,
  styles: `
    :host {
      display: block;
      width: min(720px, calc(100% - 32px));
      margin: 8px auto 0;
    }
    .plan {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 6px 12px;
      background: var(--bg-panel);
      border: 1px solid var(--border);
      border-radius: 10px;
    }
    .head {
      display: flex;
      align-items: center;
      gap: 10px;
      min-width: 0;
    }
    .plan-toggle {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      padding: 2px 0;
      font: inherit;
      font-size: 13px;
      color: var(--text-primary);
      background: none;
      border: 0;
      cursor: pointer;
    }
    .plan-toggle svg {
      color: var(--text-muted);
      transition: transform 0.15s;
    }
    .plan-toggle svg.closed {
      transform: rotate(-90deg);
    }
    .count {
      font-size: 12px;
      color: var(--text-muted);
    }
    .bar {
      flex: none;
      width: 120px;
      height: 4px;
      border-radius: 2px;
      background: var(--bg-raised);
      overflow: hidden;
    }
    .fill {
      display: block;
      height: 100%;
      background: var(--accent);
    }
    .now {
      flex: 1;
      min-width: 0;
      text-align: right;
      font-size: 12.5px;
      color: var(--text-secondary);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    ol {
      margin: 0;
      padding: 0;
      list-style: none;
      max-height: 180px;
      overflow-y: auto;
    }
    li {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 4px 6px;
      border-radius: 6px;
      font-size: 13px;
      color: var(--text-primary);
    }
    li.done {
      color: var(--text-muted);
    }
    li.done .text {
      text-decoration: line-through;
    }
    li.done svg {
      flex: none;
      color: var(--ok);
    }
    li.in_progress {
      color: var(--accent);
      font-weight: 600;
      background: var(--accent-soft);
    }
    .ring {
      flex: none;
      width: 11px;
      height: 11px;
      border: 1.5px solid var(--text-muted);
      border-radius: 50%;
      box-sizing: border-box;
    }
    .in_progress .ring {
      border-color: var(--accent);
      background: var(--accent);
    }
    .sr {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  `,
})
export class PlanPanelComponent {
  readonly items = input.required<PlanItem[]>();
  readonly collapsed = signal(false);
  readonly done = computed(() => this.items().filter((i) => i.status === 'done').length);
  readonly current = computed(
    () =>
      this.items().find((i) => i.status === 'in_progress') ??
      this.items().find((i) => i.status === 'pending'),
  );
}
