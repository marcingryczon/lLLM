import { Component, effect, input, untracked } from '@angular/core';
import type { Part, ProbeItem, Verdict } from '../../core/types';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { t } from '../../core/i18n/i18n';
import { ModelCheckModel } from './model-check.model';

const PART_KEYS: Record<Part, string> = {
  answer: 'model-check.part-answer',
  usage: 'model-check.part-usage',
  'thinking-off': 'model-check.part-thinking-off',
  tools: 'model-check.part-tools',
  vision: 'model-check.part-vision',
};
const VERDICT_KEYS: Record<Verdict, string> = {
  works: 'model-check.works',
  fails: 'model-check.fails',
  unknown: 'model-check.unknown',
};

/**
 * Ustawienia → Połączenie: what the voluntary model check found, with a verdict kept per
 * parameter. The „Sprawdź model” button sits in the model row (the section must fit the smallest
 * window); this block shows only once there is something to show.
 */
@Component({
  selector: 'app-model-check',
  imports: [TranslatePipe],
  template: `
    @if (check().rows() || check().error() || check().confirmed().length) {
      <section class="field" [attr.aria-label]="'model-check.title' | t">
        <div class="mc-head">
          <span class="hint">{{ 'model-check.hint' | t }}</span>
          @if (check().confirmed().length) {
            <button class="btn-ghost" type="button" (click)="check().forget(model().trim())">
              {{ 'model-check.forget' | t }}
            </button>
          }
        </div>
        @if (check().error(); as e) {
          <span class="mc-error" role="alert">{{ e }}</span>
        }
        @if (check().rows(); as rows) {
          <table class="mc-table">
            <thead>
              <tr>
                <th scope="col">{{ 'model-check.part' | t }}</th>
                <th scope="col">{{ 'model-check.sent' | t }}</th>
                <th scope="col">{{ 'model-check.observed' | t }}</th>
                <th scope="col">{{ 'model-check.verdict' | t }}</th>
                <th scope="col">{{ 'model-check.kept' | t }}</th>
              </tr>
            </thead>
            <tbody>
              @for (r of rows; track r.part) {
                <tr>
                  <th scope="row">{{ partLabel(r.part) }}</th>
                  <td class="mc-sent">{{ r.sent }}</td>
                  <td>{{ r.observed }}</td>
                  <td [class]="'mc-' + r.verdict">{{ verdictLabel(r.verdict) }}</td>
                  <td>
                    @if (r.part !== 'answer') {
                      <select
                        class="input"
                        [value]="keptValue(r.part)"
                        [attr.aria-label]="
                          'model-check.kept-label' | t: { part: partLabel(r.part) }
                        "
                        (change)="keep(r.part, $any($event.target).value)"
                      >
                        <option value="">{{ 'model-check.not-kept' | t }}</option>
                        <option value="works">{{ 'model-check.works' | t }}</option>
                        <option value="fails">{{ 'model-check.fails' | t }}</option>
                      </select>
                      @if (offer(r) !== null) {
                        <button
                          class="btn-ghost"
                          type="button"
                          [attr.aria-label]="
                            'model-check.accept-label' | t: { part: partLabel(r.part) }
                          "
                          (click)="check().set(model().trim(), r.part, offer(r))"
                        >
                          {{ 'model-check.accept' | t }}
                        </button>
                      }
                    }
                  </td>
                </tr>
              }
            </tbody>
          </table>
        }
      </section>
    }
  `,
  styles: `
    .mc-head {
      display: flex;
      gap: 8px;
      align-items: center;
      justify-content: space-between;
    }
    .mc-table {
      width: 100%;
      border-collapse: collapse;
      font-size: 12px;
      margin-top: 8px;
    }
    .mc-table th,
    .mc-table td {
      text-align: left;
      vertical-align: top;
      padding: 6px 8px;
      border-top: 1px solid var(--border);
    }
    .mc-table td select {
      width: auto;
      margin-bottom: 4px;
    }
    .mc-sent {
      font-family: 'Cascadia Code', Consolas, monospace;
      word-break: break-word;
    }
    .mc-works {
      color: var(--ok);
    }
    .mc-fails,
    .mc-error {
      color: var(--danger);
    }
  `,
})
export class ModelCheckComponent {
  /** The model typed in the connection section. */
  readonly model = input.required<string>();
  /** Owned by the settings view, whose model row has the button. */
  readonly check = input.required<ModelCheckModel>();

  constructor() {
    // A different model: its own verdicts, and the old rows no longer apply.
    effect(() => {
      const model = this.model().trim();
      untracked(() => {
        this.check().rows.set(null);
        if (model) void this.check().load(model);
      });
    });
  }

  partLabel(part: Part): string {
    return t(PART_KEYS[part]);
  }

  verdictLabel(verdict: Verdict): string {
    return t(VERDICT_KEYS[verdict]);
  }

  keptValue(part: Part): string {
    const kept = this.check().savedOf(part);
    return kept === null ? '' : kept ? 'works' : 'fails';
  }

  /** „Przyjmij” only when the check could tell and the kept verdict differs. */
  offer(row: ProbeItem): boolean | null {
    const verdict = this.check().acceptable(row);
    return verdict === this.check().savedOf(row.part) ? null : verdict;
  }

  keep(part: Part, value: string): void {
    void this.check().set(this.model().trim(), part, value === '' ? null : value === 'works');
  }
}
