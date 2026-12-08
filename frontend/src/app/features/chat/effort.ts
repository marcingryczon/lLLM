import { ModelEfforts } from '../../core/types';

/** Levels offered when no own list matches the model (mirrors `config::DEFAULT_EFFORTS`). */
export const DEFAULT_EFFORTS = ['none', 'low', 'medium', 'high'];

const LABELS: Record<string, string> = {
  none: 'wyłączone',
  minimal: 'minimalne',
  low: 'niskie',
  medium: 'średnie',
  high: 'wysokie',
  xhigh: 'bardzo wysokie',
};

/** `*` = any text, case ignored — the same rule as `config::effort_levels_for`. */
function matches(pattern: string, name: string): boolean {
  const re = pattern
    .trim()
    .split('*')
    .map((p) => p.replace(/[.+?^${}()|[\]\\]/g, '\\$&'))
    .join('.*');
  return new RegExp(`^${re}$`, 'is').test(name.trim());
}

/** The model's "Myślenie" levels: the first matching own list, else the defaults. */
export function effortLevels(lists: ModelEfforts[], model: string): string[] {
  return lists.find((l) => matches(l.model, model))?.levels ?? DEFAULT_EFFORTS;
}

export function effortLabel(level: string): string {
  return LABELS[level] ?? level;
}
