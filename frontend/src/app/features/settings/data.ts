import type { BackupInfo, ImportReport } from '../../core/types';
import { plural } from '../../core/plural';

export { plural };

function list(parts: string[]): string {
  return parts.length < 2
    ? parts.join('')
    : `${parts.slice(0, -1).join(', ')} i ${parts[parts.length - 1]}`;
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
    out.push(
      `${n} ${plural(n, 'wpis', 'wpisy', 'wpisów')} pamięci ${n === 1 ? 'pominięty (już jest)' : 'pominięte (już są)'}`,
    );
  }
  return out.join(' · ');
}

function when(ms: number, now: Date): string {
  const d = new Date(ms);
  const time = `${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`;
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86_400_000);
  const date =
    diff === 0
      ? 'dziś'
      : diff === 1
        ? 'wczoraj'
        : diff === -1
          ? 'jutro'
          : `${d.getDate()}.${d.getMonth() + 1}.${d.getFullYear()}`;
  return `${date}, ${time}`;
}

/** "Ostatnia kopia: dziś, 9:14 · 7 kopii, 41,2 MB". */
export function backupLine(info: BackupInfo, now = new Date()): string {
  if (!info.count || info.lastMs === null) return 'Nie ma jeszcze żadnej kopii.';
  const mb = (info.bytes / 1_048_576).toLocaleString('pl-PL', {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  return `Ostatnia kopia: ${when(info.lastMs, now)} · ${info.count} ${plural(info.count, 'kopia', 'kopie', 'kopii')}, ${mb} MB`;
}

/** When the next automatic copy comes (the app checks every minute). */
export function nextBackup(lastMs: number | null, everyHours: number, now = new Date()): string {
  const next = lastMs === null ? 0 : lastMs + Math.max(1, everyHours) * 3_600_000;
  return next <= now.getTime() ? 'następna w ciągu minuty' : `następna około: ${when(next, now)}`;
}
