import { plural } from '../../core/plural';

/** Date of a result: "dziś 14:02", "wczoraj", "2 gru", "17 maj 2025". */
export function whenLabel(ms: number, now = new Date()): string {
  const d = new Date(ms);
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86_400_000);
  if (diff === 0) return `dziś ${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`;
  if (diff === 1) return 'wczoraj';
  const date = d.toLocaleDateString('pl-PL', { day: 'numeric', month: 'short' }).replace('.', '');
  return d.getFullYear() === now.getFullYear() ? date : `${date} ${d.getFullYear()}`;
}

const ROLES: Record<string, string> = { user: 'Ty', assistant: 'Asystent', file: 'Plik' };

/** Who wrote the matching message ("" for a title hit). */
export function roleLabel(role: string): string {
  return ROLES[role] ?? '';
}

/** "7 wyników"; "50 z 63 wyników" when the backend returned only the first ones. */
export function countLabel(shown: number, total: number): string {
  if (shown < total) return `${shown} z ${total} wyników`;
  return `${total} ${plural(total, 'wynik', 'wyniki', 'wyników')}`;
}
