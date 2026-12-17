import { t } from '../../core/i18n/i18n';
import { KitItem, PromptTemplate } from '../../core/types';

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

const ARGUMENTS = '$ARGUMENTS';

/** The text after a pick and where the caret goes: a file becomes `@path `, a prompt its text. */
export function applySuggestion(
  text: string,
  token: SuggestToken,
  value: string,
): { text: string; caret: number } {
  // Commands written for other agents mark the place of the user's words.
  const slot = token.kind === '/' ? value.indexOf(ARGUMENTS) : -1;
  const insert = token.kind === '@' ? `@${value} ` : value.replaceAll(ARGUMENTS, '');
  return {
    text: text.slice(0, token.start) + insert + text.slice(token.end),
    caret: token.start + (slot < 0 ? insert.length : slot),
  };
}

/** A prompt on the "/" list; `detail` = short description shown instead of the text. */
export interface SlashPrompt extends PromptTemplate {
  detail?: string;
}

/** The user's prompts, then the others (project files, built-in); the first one with a name wins. */
export function withBuiltins(prompts: PromptTemplate[], others: SlashPrompt[]): SlashPrompt[] {
  const taken = new Set(prompts.map((p) => p.name.toLowerCase()));
  const free = others.filter(({ name }) => {
    const key = name.toLowerCase();
    return !taken.has(key) && taken.add(key);
  });
  return [...prompts, ...free];
}

/** Enabled commands and skills of the project's `.agents` folder; a skill goes as an attached file. */
export function kitPrompts(kit: KitItem[]): SlashPrompt[] {
  const on = (kind: KitItem['kind']) => kit.filter((i) => i.enabled && i.kind === kind);
  return [
    ...on('command').map((i) => ({ name: i.name, text: i.text, detail: i.description })),
    ...on('skill').map((i) => ({
      name: i.name,
      text: t('kit.use-skill', { path: i.path }),
      detail: i.description,
    })),
  ];
}

/** Named prompts containing `query` (case-insensitive), the ones starting with it first. */
export function matchPrompts<T extends PromptTemplate>(prompts: T[], query: string): T[] {
  const q = query.toLowerCase();
  const named = prompts.filter((p) => p.name && p.name.toLowerCase().includes(q));
  const starts = named.filter((p) => p.name.toLowerCase().startsWith(q));
  return [...starts, ...named.filter((p) => !starts.includes(p))];
}
