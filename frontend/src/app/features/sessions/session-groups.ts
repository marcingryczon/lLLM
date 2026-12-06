import type { Session } from '../../core/types';

export interface SessionGroup {
  label: string;
  sessions: Session[];
}

const DAY_MS = 86_400_000;
const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/**
 * The sidebar's sections (mockup "Sidebar v9"): pinned sessions first, in the order they were
 * pinned, then the rest by last activity — Dziś · Wczoraj · Ostatnie 7 dni · Starsze.
 * Empty sections are left out.
 */
export function groupSessions(list: readonly Session[], now = new Date()): SessionGroup[] {
  const pinned = list.filter(s => s.pinnedAt != null).sort((a, b) => a.pinnedAt! - b.pinnedAt!);
  const rest = list.filter(s => s.pinnedAt == null).sort((a, b) => b.updatedAt - a.updatedAt);
  const today = startOfDay(now);
  const buckets: SessionGroup[] = [
    { label: 'Dziś', sessions: [] },
    { label: 'Wczoraj', sessions: [] },
    { label: 'Ostatnie 7 dni', sessions: [] },
    { label: 'Starsze', sessions: [] },
  ];
  for (const s of rest) {
    const days = Math.round((today - startOfDay(new Date(s.updatedAt))) / DAY_MS);
    buckets[days <= 0 ? 0 : days === 1 ? 1 : days < 7 ? 2 : 3].sessions.push(s);
  }
  return [{ label: 'Przypięte', sessions: pinned }, ...buckets].filter(g => g.sessions.length > 0);
}
