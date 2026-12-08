import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { StatsModel, RANGES } from './stats.model';
import { Bar, dayLabel, seconds, shortDay, shortNumber, speed } from './stats-format';

/** "Statystyki": conversations, replies, tokens and speed per model, replies per day. */
@Component({
  selector: 'app-stats',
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
        label: 'Rozmowy',
        value: shortNumber(s.sessions),
        sub: `${shortNumber(s.messages)} wiadomości`,
      },
      {
        label: 'Odpowiedzi',
        value: shortNumber(s.replies),
        sub: `śr. 1. token ${seconds(s.firstTokenMs)}`,
      },
      {
        label: 'Tokeny wejścia',
        value: shortNumber(s.promptTokens),
        sub: `śr. ${shortNumber(Math.round(perReply))} na odpowiedź`,
      },
      {
        label: 'Tokeny wyjścia',
        value: shortNumber(s.completionTokens),
        sub: `śr. ${speed(s.tokensPerS)} tok/s`,
      },
    ];
  });

  readonly weekly = computed(() => this.model.bars().some((b) => b.from !== b.to));
  readonly unit = computed(() => (this.weekly() ? 'tygodniowo' : 'dziennie'));

  /** "3 gru" or "1–7 wrz" (a week). */
  when(b: Bar): string {
    return b.from === b.to ? shortDay(b.from) : `${shortDay(b.from)} – ${shortDay(b.to)}`;
  }

  /** Tooltip heading: the day in full, or the week. */
  whenLong(b: Bar): string {
    return b.from === b.to ? dayLabel(b.from) : `tydzień ${this.when(b)}`;
  }

  ngOnInit(): void {
    void this.model.load();
  }
}
