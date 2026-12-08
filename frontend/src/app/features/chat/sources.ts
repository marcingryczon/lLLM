import type { Message } from '../../core/types';

/** A web page behind a reply: read with `fetch_url`, or only found with `web_search`. */
export interface Source {
  url: string;
  title: string;
  host: string;
  read: boolean;
}

/** Search results shown when the model did not open any page. */
const MAX_SEARCH_SOURCES = 5;

function webUrl(text: string): URL | null {
  try {
    const u = new URL(text.trim());
    return u.protocol === 'http:' || u.protocol === 'https:' ? u : null;
  } catch {
    return null;
  }
}

/** `web_search` output: "1. title\nurl\nsnippet" blocks (see `web::format_results`). */
function searchResults(output: string): { url: string; title: string }[] {
  const found: { url: string; title: string }[] = [];
  for (const block of output.split('\n\n')) {
    const [head = '', link = ''] = block.split('\n');
    const title = /^\d+\.\s+(.*)$/.exec(head)?.[1];
    const u = title !== undefined ? webUrl(link) : null;
    if (u) found.push({ url: u.href, title: title!.trim() || u.host });
  }
  return found;
}

/**
 * Sources of each answer, keyed by the id of the turn's final assistant message: the pages the
 * model read (`fetch_url`), or — when it only searched — the first search results.
 */
export function sourcesByAnswer(messages: Message[]): Map<number, Source[]> {
  const out = new Map<number, Source[]>();
  let read: Source[] = [];
  let found: { url: string; title: string }[] = [];
  const reset = () => {
    read = [];
    found = [];
  };
  for (const m of messages) {
    if (m.role === 'user') {
      reset();
    } else if (m.role === 'tool' && !m.isError && m.toolName === 'web_search') {
      found.push(...searchResults(m.content));
    } else if (m.role === 'tool' && !m.isError && m.toolName === 'fetch_url') {
      const u = webUrl(m.content.split('\n', 1)[0]);
      if (u && !read.some((s) => s.url === u.href)) {
        const title = found.find((f) => f.url === u.href)?.title ?? u.host;
        read.push({ url: u.href, title, host: u.host, read: true });
      }
    } else if (m.role === 'assistant' && !m.toolCalls) {
      const seen = new Set<string>();
      const list = read.length
        ? read
        : found
            .filter((f) => !seen.has(f.url) && seen.add(f.url))
            .slice(0, MAX_SEARCH_SOURCES)
            .map((f) => ({ ...f, host: new URL(f.url).host, read: false }));
      if (list.length) out.set(m.id, list);
      reset();
    }
  }
  return out;
}
