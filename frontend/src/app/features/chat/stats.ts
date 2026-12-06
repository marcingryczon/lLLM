import type { Message, ReplyStats } from '../../core/types';

function tokens(n: number): string {
  if (n === 1) return '1 token';
  const last = n % 10;
  const lastTwo = n % 100;
  return `${n} ${last >= 2 && last <= 4 && (lastTwo < 12 || lastTwo > 14) ? 'tokeny' : 'tokenów'}`;
}

const decimal = (n: number) => n.toFixed(1).replace('.', ',');

/** Line under a reply, e.g. "1234 tokenów · 42,1 tok/s · 1. token po 0,8 s". */
export function statsLabel(s: ReplyStats | null | undefined): string {
  if (!s) return '';
  const parts: string[] = [];
  if (s.completionTokens != null) {
    parts.push(tokens(s.completionTokens));
    if (s.genMs) parts.push(`${decimal((s.completionTokens * 1000) / s.genMs)} tok/s`);
  }
  if (s.firstTokenMs != null) parts.push(`1. token po ${decimal(s.firstTokenMs / 1000)} s`);
  return parts.join(' · ');
}

/** Short token count for the context meter: 940 · 1,2k · 33k · 1,2M. */
export function shortTokens(n: number): string {
  const short = (v: number, unit: string) => `${v < 10 ? decimal(v) : Math.round(v)}${unit}`;
  if (n >= 1_000_000) return short(n / 1_000_000, 'M');
  if (n >= 1000) return short(n / 1000, 'k');
  return String(n);
}

/** Tokens the conversation takes now: prompt + reply of the latest reply that reported usage. */
export function contextUsed(messages: readonly Message[]): number | null {
  for (let i = messages.length - 1; i >= 0; i--) {
    const s = messages[i].stats;
    if (s?.promptTokens != null) return s.promptTokens + (s.completionTokens ?? 0);
  }
  return null;
}
