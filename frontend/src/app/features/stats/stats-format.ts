import type { DayUsage } from '../../core/types';
import { currentLanguage, t } from '../../core/i18n/i18n';

const num = (n: number, digits = 0) =>
  n.toLocaleString(currentLanguage(), { maximumFractionDigits: digits, minimumFractionDigits: 0 });
const one = (n: number) =>
  n.toLocaleString(currentLanguage(), { minimumFractionDigits: 1, maximumFractionDigits: 1 });

/** 48 · 2600 · 15,4 tys. · 186 tys. · 2,4 mln */
export function shortNumber(n: number): string {
  if (n >= 1_000_000) return t('stats.millions', { n: num(n / 1_000_000, 1) });
  if (n >= 100_000) return t('stats.thousands', { n: num(Math.round(n / 1000)) });
  if (n >= 10_000) return t('stats.thousands', { n: num(n / 1000, 1) });
  return num(n);
}

/** Milliseconds as "0,9 s"; no data = "—". */
export function seconds(ms: number | null | undefined): string {
  return ms == null ? '—' : `${one(ms / 1000)} s`;
}

/** Tokens per second as "38,2"; no data = "—". */
export function speed(tps: number | null | undefined): string {
  return tps == null ? '—' : one(tps);
}

const date = (iso: string) => {
  const [y, m, d] = iso.split('-').map(Number);
  return new Date(y, m - 1, d);
};

/** "3 gru" (axis). */
export function shortDay(iso: string): string {
  return date(iso)
    .toLocaleDateString(currentLanguage(), { day: 'numeric', month: 'short' })
    .replace('.', '');
}

/** "czwartek, 3 grudnia" (tooltip). */
export function dayLabel(iso: string): string {
  return date(iso).toLocaleDateString(currentLanguage(), {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
  });
}

export interface Bar {
  from: string;
  to: string;
  replies: number;
  tokens: number;
  /** Percent of the tallest bar. */
  height: number;
}

/** Most days a chart shows one by one; a longer period is shown in weeks. */
export const MAX_DAY_BARS = 62;

/** One bar per day, or per 7 days (oldest first) when the period is longer than `MAX_DAY_BARS`. */
export function bars(days: DayUsage[]): Bar[] {
  const size = days.length > MAX_DAY_BARS ? 7 : 1;
  const out: Bar[] = [];
  for (let i = 0; i < days.length; i += size) {
    const chunk = days.slice(i, i + size);
    out.push({
      from: chunk[0].day,
      to: chunk[chunk.length - 1].day,
      replies: chunk.reduce((s, d) => s + d.replies, 0),
      tokens: chunk.reduce((s, d) => s + d.tokens, 0),
      height: 0,
    });
  }
  const max = Math.max(0, ...out.map((b) => b.replies));
  return out.map((b) => ({ ...b, height: max ? Math.round((b.replies / max) * 100) : 0 }));
}
