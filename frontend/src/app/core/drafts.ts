/** Unsent text of every conversation (`''` = new chat), kept when the window reloads or the app
 * restarts. Text only: picked files stay in the running window. */
const DRAFTS_KEY = 'lllm.drafts';
/** Oldest drafts beyond this many are dropped. */
const MAX_DRAFTS = 50;

/** [session, text] in the order they were last written. */
function read(): [string, string][] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(DRAFTS_KEY) ?? '[]');
    return Array.isArray(stored) ? (stored as [string, string][]) : [];
  } catch {
    return [];
  }
}

export function readDraft(session: string): string {
  return read().find(([key]) => key === session)?.[1] ?? '';
}

/** Deleted conversations: a pane still showing one must not write its text back. */
const forgotten = new Set<string>();

/** A conversation was deleted: its unsent text goes too. */
export function forgetDraft(session: string): void {
  writeDraft(session, '');
  forgotten.add(session);
}

/** Keeps `text` for the conversation; an empty one removes it. */
export function writeDraft(session: string, text: string): void {
  if (forgotten.has(session)) return;
  const before = read();
  const list = before.filter(([key]) => key !== session);
  if (text.trim()) list.push([session, text]);
  else if (list.length === before.length) return;
  try {
    if (list.length) localStorage.setItem(DRAFTS_KEY, JSON.stringify(list.slice(-MAX_DRAFTS)));
    else localStorage.removeItem(DRAFTS_KEY);
  } catch {
    // storage full or unavailable: the draft lives only in this window
  }
}
