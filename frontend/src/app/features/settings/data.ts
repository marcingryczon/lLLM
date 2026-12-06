import type { BackupInfo, ImportReport } from '../../core/types';

/** Polish plural: `one` for 1, `few` for 2–4 (not 12–14, also 22–24…), `many` otherwise. */
export function plural(n: number, one: string, few: string, many: string): string {
  if (n === 1) return one;
  const tens = n % 100;
  const units = n % 10;
  return units >= 2 && units <= 4 && (tens < 12 || tens > 14) ? few : many;
}

function list(parts: string[]): string {
  return parts.length < 2 ? parts.join('') : `${parts.slice(0, -1).join(', ')} i ${parts[parts.length - 1]}`;
}

/** One line under "Importuj z pliku…": what was added, then what was skipped. */
export function importSummary(r: ImportReport): string {
  const added: string[] = [];
  if (r.sessions) added.push(`${r.sessions} ${plural(r.sessions, 'rozmowę', 'rozmowy', 'rozmów')}`);
  if (r.memory) added.push(`${r.memory} ${plural(r.memory, 'wpis', 'wpisy', 'wpisów')} pamięci`);
  if (r.settings) added.push('ustawienia');
  const out = [added.length ? `Zaimportowano ${list(added)}` : 'Nic nowego do zaimportowania'];
  const skipped = (n: number, one: string, few: string, many: string) =>
    `${n} ${plural(n, one, few, many)} ${n === 1 ? 'pominięta (już jest)' : 'pominięte (już są)'}`;
  if (r.sessionsSkipped) out.push(skipped(r.sessionsSkipped, 'rozmowa', 'rozmowy', 'rozmów'));
  if (r.memorySkipped) {
    const n = r.memorySkipped;
    out.push(`${n} ${plural(n, 'wpis', 'wpisy', 'wpisów')} pamięci ${n === 1 ? 'pominięty (już jest)' : 'pominięte (już są)'}`);
  }
  return out.join(' · ');
}

function when(ms: number, now: Date): string {
  const d = new Date(ms);
  const time = `${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`;
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86_400_000);
  const date = diff === 0 ? 'dziś' : diff === 1 ? 'wczoraj' : `${d.getDate()}.${d.getMonth() + 1}.${d.getFullYear()}`;
  return `${date}, ${time}`;
}

/** "Ostatnia kopia: dziś, 9:14 · 7 kopii, 41,2 MB". */
export function backupLine(info: BackupInfo, now = new Date()): string {
  if (!info.count || info.lastMs === null) return 'Nie ma jeszcze żadnej kopii.';
  const mb = (info.bytes / 1_048_576).toLocaleString('pl-PL', { minimumFractionDigits: 1, maximumFractionDigits: 1 });
  return `Ostatnia kopia: ${when(info.lastMs, now)} · ${info.count} ${plural(info.count, 'kopia', 'kopie', 'kopii')}, ${mb} MB`;
}
