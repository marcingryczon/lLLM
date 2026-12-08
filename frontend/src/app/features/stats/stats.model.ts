import { computed, Injectable, signal } from '@angular/core';
import { TauriService } from '../../core/tauri.service';
import type { UsageStats } from '../../core/types';
import { bars } from './stats-format';

/** Periods of the "Statystyki" view (days; 0 = everything). */
export const RANGES = [
  { days: 7, label: '7 dni' },
  { days: 30, label: '30 dni' },
  { days: 0, label: 'Wszystko' },
] as const;

/** The "Statystyki" view: the chosen period and its numbers. */
@Injectable()
export class StatsModel {
  readonly days = signal<number>(30);
  readonly stats = signal<UsageStats | null>(null);
  readonly error = signal<string | null>(null);
  readonly bars = computed(() => bars(this.stats()?.days ?? []));
  /** Bar with the most replies (for "najwięcej: n"). */
  readonly peak = computed(() =>
    this.bars().reduce<ReturnType<typeof bars>[number] | null>(
      (m, b) => (b.replies > (m?.replies ?? 0) ? b : m),
      null,
    ),
  );

  constructor(private readonly tauri: TauriService) {}

  async load(days = this.days()): Promise<void> {
    this.days.set(days);
    try {
      const stats = await this.tauri.usageStats(days > 0 ? days : null);
      if (this.days() === days) this.stats.set(stats);
      this.error.set(null);
    } catch (e) {
      this.error.set(String(e));
    }
  }
}
