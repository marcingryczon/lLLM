/** Ctrl+F in the open conversation: matches in the rendered message text (`.msg-content`). */

const FOLD: Record<string, string> = {
  ą: 'a',
  ć: 'c',
  ę: 'e',
  ł: 'l',
  ń: 'n',
  ó: 'o',
  ś: 's',
  ź: 'z',
  ż: 'z',
};

/** Lower case without Polish diacritics, one character per character (offsets stay valid). */
export function foldText(text: string): string {
  let out = '';
  for (const ch of text) {
    const lower = ch.toLowerCase();
    const one = lower.length === 1 ? lower : ch;
    out += FOLD[one] ?? one;
  }
  return out;
}

/** Ranges of `query` in the message text under `root`, in document order (within one text node). */
export function findRanges(root: ParentNode, query: string): Range[] {
  const needle = foldText(query.trim());
  if (!needle) return [];
  const ranges: Range[] = [];
  for (const content of Array.from(root.querySelectorAll('.msg-content'))) {
    const walker = document.createTreeWalker(content, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const hay = foldText(node.nodeValue ?? '');
      for (let at = hay.indexOf(needle); at >= 0; at = hay.indexOf(needle, at + needle.length)) {
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + needle.length);
        ranges.push(range);
      }
    }
  }
  return ranges;
}
