import type { Session } from '../../core/types';
import { t } from '../../core/i18n/i18n';

export interface SessionGroup {
  label: string;
  sessions: Session[];
}

/**
 * The first `count` rows of the list, in the sections they belong to (the sidebar draws a long
 * list a part at a time). Sections left without rows are dropped; all fits = the same array.
 */
export function firstRows(groups: SessionGroup[], count: number): SessionGroup[] {
  if (groups.reduce((n, g) => n + g.sessions.length, 0) <= count) return groups;
  const out: SessionGroup[] = [];
  let left = count;
  for (const g of groups) {
    if (left <= 0) break;
    out.push(g.sessions.length <= left ? g : { ...g, sessions: g.sessions.slice(0, left) });
    left -= g.sessions.length;
  }
  return out;
}

const DAY_MS = 86_400_000;
const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/**
 * The sidebar's sections (mockup "Sidebar v9"): pinned sessions first, in the order they were
 * pinned, then the rest by last activity — Dziś · Wczoraj · Ostatnie 7 dni · Starsze.
 * Empty sections are left out. Subtasks (mockup `Czat v18`) follow right after the session that
 * started them, in its section, newest first; one whose parent is gone is listed like any other.
 */
export function groupSessions(all: readonly Session[], now = new Date()): SessionGroup[] {
  const ids = new Set(all.map((s) => s.id));
  const isChild = (s: Session) => !!s.parentId && ids.has(s.parentId);
  const children = all.filter(isChild).sort((a, b) => b.updatedAt - a.updatedAt);
  const list = all.filter((s) => !isChild(s));
  const pinned = list.filter((s) => s.pinnedAt != null).sort((a, b) => a.pinnedAt! - b.pinnedAt!);
  const rest = list.filter((s) => s.pinnedAt == null).sort((a, b) => b.updatedAt - a.updatedAt);
  const today = startOfDay(now);
  const buckets: SessionGroup[] = [
    { label: t('sessions.today'), sessions: [] },
    { label: t('sessions.yesterday'), sessions: [] },
    { label: t('sessions.last-week'), sessions: [] },
    { label: t('sessions.older'), sessions: [] },
  ];
  for (const s of rest) {
    const days = Math.round((today - startOfDay(new Date(s.updatedAt))) / DAY_MS);
    buckets[days <= 0 ? 0 : days === 1 ? 1 : days < 7 ? 2 : 3].sessions.push(s);
  }
  const withChildren = (g: SessionGroup): SessionGroup => ({
    ...g,
    sessions: g.sessions.flatMap((p) => [p, ...children.filter((c) => c.parentId === p.id)]),
  });
  return [{ label: t('sessions.pinned'), sessions: pinned }, ...buckets]
    .filter((g) => g.sessions.length > 0)
    .map(withChildren);
}
