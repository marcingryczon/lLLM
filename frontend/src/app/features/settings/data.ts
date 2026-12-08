import type { BackupInfo, ImportReport } from '../../core/types';
import { currentLanguage, t } from '../../core/i18n/i18n';
/** "a, b i c" / "a, b, and c". */
function list(parts: string[]): string {
  return new Intl.ListFormat(currentLanguage(), { type: 'conjunction' }).format(parts);
}

/** One line under "Importuj z pliku…": what was added, then what was skipped. */
export function importSummary(r: ImportReport): string {
  const added: string[] = [];
  if (r.sessions) added.push(t('data.sessions', { count: r.sessions }));
  if (r.memory) added.push(t('data.memory', { count: r.memory }));
  if (r.settings) added.push(t('data.settings'));
  const out = [added.length ? t('data.imported', { list: list(added) }) : t('data.nothing-new')];
  if (r.sessionsSkipped) out.push(t('data.sessions-skipped', { count: r.sessionsSkipped }));
  if (r.memorySkipped) out.push(t('data.memory-skipped', { count: r.memorySkipped }));
  return out.join(' · ');
}

function when(ms: number, now: Date): string {
  const d = new Date(ms);
  const time = `${d.getHours()}:${String(d.getMinutes()).padStart(2, '0')}`;
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86_400_000);
  const date =
    diff === 0
      ? t('data.today')
      : diff === 1
        ? t('data.yesterday')
        : diff === -1
          ? t('data.tomorrow')
          : d.toLocaleDateString(currentLanguage());
  return `${date}, ${time}`;
}

/** "Ostatnia kopia: dziś, 9:14 · 7 kopii, 41,2 MB". */
export function backupLine(info: BackupInfo, now = new Date()): string {
  if (!info.count || info.lastMs === null) return t('data.no-copies');
  const mb = (info.bytes / 1_048_576).toLocaleString(currentLanguage(), {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  return t('data.last-copy', {
    when: when(info.lastMs, now),
    copies: t('data.copies', { count: info.count }),
    mb,
  });
}

/** When the next automatic copy comes (the app checks every minute). */
export function nextBackup(lastMs: number | null, everyHours: number, now = new Date()): string {
  const next = lastMs === null ? 0 : lastMs + Math.max(1, everyHours) * 3_600_000;
  return next <= now.getTime() ? t('data.next-soon') : t('data.next-at', { when: when(next, now) });
}
