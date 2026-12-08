import type { AgentToolPayload, AttachmentInfo } from '../../core/types';
import { shortNumber } from '../stats/stats-format';
import { shortTokens } from './stats';
import { t } from '../../core/i18n/i18n';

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

const chars = (n: number) => `≈${shortNumber(n).replace(/ /g, ' ')} ${t('waiting.chars-word')}`;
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
    if (!path) return t('waiting.tool-result', { tool: lastTool.name });
    const size = lastTool.output ? ` (${chars(lastTool.output.length)})` : '';
    return t('waiting.tool-file', { name: baseName(path), size });
  }
  const texts = attachments.filter((a) => a.kind !== 'image');
  const images = attachments.filter((a) => a.kind === 'image');
  if (texts.length === 1)
    return t('waiting.reads-file', { name: texts[0].name, size: chars(texts[0].chars) });
  if (texts.length > 1) {
    const total = texts.reduce((sum, a) => sum + a.chars, 0);
    return t('waiting.reads-files', { count: texts.length, size: chars(total) });
  }
  if (images.length === 1) return t('waiting.views-image', { name: images[0].name });
  if (images.length > 1) return t('waiting.views-images', { count: images.length });
  return historyTokens && historyTokens >= 1000
    ? t('waiting.question-history', { tokens: shortTokens(historyTokens) })
    : t('waiting.question');
}
