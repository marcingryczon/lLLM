import { PromptTemplate } from '../../core/types';

/** The word under the caret that opens a suggestion list: `@file` anywhere, `/prompt` at the start. */
export interface SuggestToken {
  kind: '@' | '/';
  /** Text typed after the trigger, up to the caret. */
  query: string;
  /** Range of the whole word replaced by a pick. */
  start: number;
  end: number;
}

export function activeToken(text: string, caret: number): SuggestToken | null {
  let start = caret;
  while (start > 0 && !/\s/.test(text[start - 1])) start--;
  let end = caret;
  while (end < text.length && !/\s/.test(text[end])) end++;
  const typed = text.slice(start, caret);
  const kind = typed[0];
  const query = typed.slice(1);
  if (kind === '@') return { kind, query, start, end };
  if (kind === '/' && !text.slice(0, start).trim() && !query.includes('/')) {
    return { kind, query, start, end };
  }
  return null;
}

/** The text after a pick and where the caret goes: a file becomes `@path `, a prompt its text. */
export function applySuggestion(
  text: string,
  token: SuggestToken,
  value: string,
): { text: string; caret: number } {
  const insert = token.kind === '@' ? `@${value} ` : value;
  return {
    text: text.slice(0, token.start) + insert + text.slice(token.end),
    caret: token.start + insert.length,
  };
}

/** Named prompts containing `query` (case-insensitive), the ones starting with it first. */
export function matchPrompts(prompts: PromptTemplate[], query: string): PromptTemplate[] {
  const q = query.toLowerCase();
  const named = prompts.filter((p) => p.name && p.name.toLowerCase().includes(q));
  const starts = named.filter((p) => p.name.toLowerCase().startsWith(q));
  return [...starts, ...named.filter((p) => !starts.includes(p))];
}
