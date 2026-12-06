import type { Assistant } from '../../core/types';

/** Second line of an assistant in the composer's "Asystent" menu: its model and agent mode. */
export function assistantLine(a: Assistant): string {
  const model = a.model.trim() || 'model rozmowy';
  const mode = a.agent === true ? 'agent' : a.agent === false ? 'bez agenta' : 'tryb rozmowy';
  return `${model} · ${mode}`;
}
