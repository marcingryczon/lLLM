import type { Message, ReplyStats } from '../../core/types';
import { fmt, t } from '../../core/i18n/i18n';

const tokens = (n: number) => t('stats.tokens', { count: n });

const decimal = (n: number) => fmt(n, 1);

/** Line under a reply, e.g. "1234 tokenów · 42,1 tok/s · 1. token po 0,8 s". */
export function statsLabel(s: ReplyStats | null | undefined): string {
  if (!s) return '';
  const parts: string[] = [];
  if (s.completionTokens != null) {
    parts.push(tokens(s.completionTokens));
    if (s.genMs) parts.push(`${decimal((s.completionTokens * 1000) / s.genMs)} tok/s`);
  }
  if (s.firstTokenMs != null)
    parts.push(t('stats.first-token', { seconds: decimal(s.firstTokenMs / 1000) }));
  return parts.join(' · ');
}

/** Short token count for the context meter: 940 · 1,2k · 33k · 1,2M. */
export function shortTokens(n: number): string {
  const short = (v: number, unit: string) => `${v < 10 ? decimal(v) : Math.round(v)}${unit}`;
  if (n >= 1_000_000) return short(n / 1_000_000, 'M');
  if (n >= 1000) return short(n / 1000, 'k');
  return String(n);
}

/** Tokens one stored message adds to a request, estimated like `context::estimate_tokens`
 * (~3 characters per token, a little per message; reasoning is not sent back). */
export function estimateTokens(m: Pick<Message, 'content' | 'toolCalls'>): number {
  const chars = [...(m.content ?? '')].length + [...(m.toolCalls ?? '')].length;
  return Math.ceil(chars / 3) + 4;
}

/** What the context meter shows: tokens, and whether part of them is an estimate. */
export interface ContextUsage {
  tokens: number;
  approx: boolean;
}

/** Usage the server reported for the running reply's latest model call (agent steps). */
export interface LiveUsage {
  promptTokens: number;
  completionTokens: number | null;
}

/**
 * Tokens the conversation takes now. The base is the server's count for the latest model call
 * (a running reply's step, else the newest stored reply that reported usage); what came after
 * it — a stopped reply, a new question — is added as an estimate, and a compaction made after
 * it swaps the summarized messages for their summary. `approx` = an estimate is part of it.
 */
export function contextUsage(
  messages: readonly Message[],
  summary: { upto: number; text: string; createdAt: number } | null,
  live: LiveUsage | null,
): ContextUsage | null {
  if (live) return { tokens: live.promptTokens + (live.completionTokens ?? 0), approx: false };
  let at = -1;
  for (let i = messages.length - 1; i >= 0; i--) {
    if (messages[i].stats?.promptTokens != null) {
      at = i;
      break;
    }
  }
  if (at < 0) return null;
  const s = messages[at].stats!;
  let tokens = s.promptTokens! + (s.completionTokens ?? 0);
  const later = messages.slice(at + 1);
  let approx = later.length > 0;
  tokens += later.reduce((sum, m) => sum + estimateTokens(m), 0);
  if (summary && summary.createdAt > messages[at].timestamp) {
    const gone = messages.slice(0, at + 1).filter((m) => m.id <= summary.upto);
    tokens += estimateTokens({ content: summary.text, toolCalls: null });
    tokens -= gone.reduce((sum, m) => sum + estimateTokens(m), 0);
    approx = true;
  }
  return { tokens: Math.max(tokens, 0), approx };
}

/** Tokens the conversation takes now: prompt + reply of the latest reply that reported usage. */
export function contextUsed(messages: readonly Message[]): number | null {
  for (let i = messages.length - 1; i >= 0; i--) {
    const s = messages[i].stats;
    if (s?.promptTokens != null) return s.promptTokens + (s.completionTokens ?? 0);
  }
  return null;
}
