import { marked } from 'marked';

/** Shortest time between two updates of the reply being written. */
const FRAME_MS = 33;
/** Longest one: a huge open block (a long program) still has to be parsed whole every time. */
const MAX_FRAME_MS = 250;

/** How long to wait with the next update, by the length of the block still being written. */
export function frameDelay(openChars: number): number {
  return Math.min(MAX_FRAME_MS, Math.max(FRAME_MS, Math.round(openChars / 100)));
}

/**
 * How much of `md` is finished blocks: text arriving later cannot change how they look.
 * The last block is never finished, and neither is a line still being written („2” may become
 * „2. next item” of the list above).
 */
function finishedLength(md: string): number {
  const lines = md.slice(0, md.lastIndexOf('\n') + 1);
  const tokens = marked.lexer(lines);
  while (tokens.at(-1)?.type === 'space') tokens.pop();
  let length = 0;
  for (const token of tokens.slice(0, -1)) {
    // Raw HTML may be closed, and a link definition used, only further on.
    if (token.type === 'html' || token.type === 'def') break;
    // A formula on its own lines that is not closed yet.
    if (
      token.type === 'paragraph' &&
      /^ {0,3}(\$\$|\\\[)/.test(token.raw) &&
      !/(\$\$|\\\])\s*$/.test(token.raw)
    ) {
      break;
    }
    if (!lines.startsWith(token.raw, length)) break;
    length += token.raw.length;
  }
  return length;
}

/**
 * A growing Markdown text rendered in parts: finished blocks once, only the last one again on
 * each update. Finished parts are the same objects every time, so the view leaves them alone.
 */
export class LiveBlocks<T> {
  private done = '';
  private parts: T[] = [];

  constructor(private readonly render: (md: string) => T) {}

  /** Length of the block still being written. */
  open = 0;

  update(text: string): T[] {
    const md = text.replace(/\r\n?/g, '\n');
    if (!md.startsWith(this.done)) {
      this.done = '';
      this.parts = [];
    }
    let rest = md.slice(this.done.length);
    const finished = finishedLength(rest);
    if (finished && rest.slice(0, finished).trim()) {
      const part = rest.slice(0, finished);
      this.parts = [...this.parts, this.render(part)];
      this.done += part;
      rest = rest.slice(finished);
    }
    this.open = rest.length;
    return rest.trim() ? [...this.parts, this.render(rest)] : this.parts;
  }
}
