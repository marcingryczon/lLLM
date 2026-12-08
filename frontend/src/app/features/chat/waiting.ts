import type { AgentToolPayload, AttachmentInfo } from '../../core/types';
import { plural } from '../../core/plural';
import { shortNumber } from '../stats/stats-format';
import { shortTokens } from './stats';

/** What the chat knows while the model has not written anything yet. */
export interface Waiting {
  /** Files attached to the question being answered. */
  attachments: readonly AttachmentInfo[];
  /** The agent's last finished tool call (the model now reads its result), if any. */
  lastTool: AgentToolPayload | null;
  /** Seconds since the request went out (or since the tool finished). */
  seconds: number;
  /** Tokens the conversation took in the previous reply. */
  historyTokens: number | null;
}

const chars = (n: number) => `≈${shortNumber(n).replace(/ /g, ' ')} znaków`;
const baseName = (path: string) => path.split(/[\\/]/).pop() || path;

function pathOf(args: string): string | null {
  try {
    const path = (JSON.parse(args) as { path?: unknown }).path;
    return typeof path === 'string' && path ? path : null;
  } catch {
    return null;
  }
}

/** The status shown instead of bare typing dots (mockup `Czat v17`). */
export function waitingLabel(w: Waiting): string {
  return main(w) + (w.seconds >= 1 ? ` · ${w.seconds} s` : '');
}

function main({ attachments, lastTool, historyTokens }: Waiting): string {
  if (lastTool) {
    const path = lastTool.name === 'read_file' ? pathOf(lastTool.arguments) : null;
    if (!path) return `Model analizuje wynik: ${lastTool.name}`;
    const size = lastTool.output ? ` (${chars(lastTool.output.length)})` : '';
    return `Model analizuje plik „${baseName(path)}”${size}`;
  }
  const texts = attachments.filter((a) => a.kind !== 'image');
  const images = attachments.filter((a) => a.kind === 'image');
  if (texts.length === 1) return `Model czyta plik „${texts[0].name}” (${chars(texts[0].chars)})`;
  if (texts.length > 1) {
    const total = texts.reduce((sum, a) => sum + a.chars, 0);
    return `Model czyta ${texts.length} ${plural(texts.length, 'plik', 'pliki', 'plików')} (${chars(total)})`;
  }
  if (images.length === 1) return `Model ogląda obraz „${images[0].name}”`;
  if (images.length > 1)
    return `Model ogląda ${images.length} ${plural(images.length, 'obraz', 'obrazy', 'obrazów')}`;
  return historyTokens && historyTokens >= 1000
    ? `Model przetwarza pytanie i ${shortTokens(historyTokens)} tokenów rozmowy`
    : 'Model przetwarza pytanie';
}
