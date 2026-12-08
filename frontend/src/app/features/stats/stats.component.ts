import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { StatsModel, RANGES } from './stats.model';
import { Bar, dayLabel, seconds, shortDay, shortNumber, speed } from './stats-format';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { t } from '../../core/i18n/i18n';

/** "Statystyki": conversations, replies, tokens and speed per model, replies per day. */
@Component({
  selector: 'app-stats',
  imports: [TranslatePipe],
  providers: [StatsModel],
  templateUrl: './stats.component.html',
  styleUrl: './stats.component.scss',
})
export class StatsComponent implements OnInit {
  readonly model = inject(StatsModel);
  readonly ranges = RANGES;
  readonly n = shortNumber;
  readonly seconds = seconds;
  readonly speed = speed;
  readonly shortDay = shortDay;
  /** Bar under the pointer (index), for the tooltip. */
  readonly hover = signal<number | null>(null);

  readonly tiles = computed(() => {
    const s = this.model.stats();
    if (!s) return [];
    const perReply = s.replies ? s.promptTokens / s.replies : 0;
    return [
      {
        label: t('stats.sessions'),
        value: shortNumber(s.sessions),
        sub: t('stats.messages', { n: shortNumber(s.messages) }),
      },
      {
        label: t('stats.replies'),
        value: shortNumber(s.replies),
        sub: t('stats.avg-first-token', { s: seconds(s.firstTokenMs) }),
      },
      {
        label: t('stats.prompt-tokens'),
        value: shortNumber(s.promptTokens),
        sub: t('stats.per-reply', { n: shortNumber(Math.round(perReply)) }),
      },
      {
        label: t('stats.completion-tokens'),
        value: shortNumber(s.completionTokens),
        sub: t('stats.avg-speed', { n: speed(s.tokensPerS) }),
      },
    ];
  });

  readonly weekly = computed(() => this.model.bars().some((b) => b.from !== b.to));
  readonly unit = computed(() => t(this.weekly() ? 'stats.weekly' : 'stats.daily'));

  /** "3 gru" or "1–7 wrz" (a week). */
  when(b: Bar): string {
    return b.from === b.to ? shortDay(b.from) : `${shortDay(b.from)} – ${shortDay(b.to)}`;
  }

  /** Tooltip heading: the day in full, or the week. */
  whenLong(b: Bar): string {
    return b.from === b.to ? dayLabel(b.from) : t('stats.week', { when: this.when(b) });
  }

  ngOnInit(): void {
    void this.model.load();
  }
}
