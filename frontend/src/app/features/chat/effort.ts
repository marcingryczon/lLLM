import { ModelEfforts } from '../../core/types';

/** Levels offered when no own list matches the model (mirrors `config::DEFAULT_EFFORTS`). */
export const DEFAULT_EFFORTS = ['none', 'low', 'medium', 'high'];

/** `*` = any text, case ignored — the same rule as `config::effort_levels_for`. */
function matches(pattern: string, name: string): boolean {
  const re = pattern
    .trim()
    .split('*')
    .map((p) => p.replace(/[.+?^${}()|[\]\\]/g, '\\$&'))
    .join('.*');
  return new RegExp(`^${re}$`, 'is').test(name.trim());
}

/** Levels of model families known by name (mirrors `model_family::family` and `efforts`). */
export function familyEfforts(model: string): string[] | undefined {
  const name = model.toLowerCase();
  // Gemma 4: thinking switched on and off in its template (`model_family::Family::Gemma4`).
  if (/gemma[-_ ]?4/.test(name)) return ['none', 'on'];
  if (name.includes('qwen4')) return ['none', 'low', 'high', 'xhigh'];
  if (!name.includes('qwen3')) return undefined;
  const singleMode = ['coder', '2507', 'instruct', 'thinking'].some((w) => name.includes(w));
  return singleMode ? [] : ['none'];
}

/** The model's "Myślenie" levels: the first matching own list, else its family's, else the defaults. */
export function effortLevels(lists: ModelEfforts[], model: string): string[] {
  return (
    lists.find((l) => matches(l.model, model))?.levels ?? familyEfforts(model) ?? DEFAULT_EFFORTS
  );
}

/** A level is shown exactly as written (it is also what the server gets), never translated. */
export function effortLabel(level: string): string {
  return level;
}
