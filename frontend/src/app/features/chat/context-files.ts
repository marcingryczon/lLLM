import type { ContextFile } from '../../core/types';
import { t } from '../../core/i18n/i18n';

/** The folder holding a file (Windows or POSIX path); '' when there is none. */
function folderOf(path: string): string {
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts.length > 1 ? parts[parts.length - 2] : '';
}

/**
 * "umowa.pdf (3), README.md — Alpha (1), README.md — Beta (2, zmieniony później)": the documents
 * whose parts went with a message. Files of one name get their folder (the whole path when the
 * folder is the same too); a file changed since then says so. Older entries keep just the name.
 */
export function contextLabel(files: readonly ContextFile[]): string {
  const named = (name: string) => files.filter((f) => f.name === name);
  return files
    .map((f) => {
      const twins = named(f.name).filter((x) => x.path);
      let label = f.name;
      if (f.path && twins.length > 1) {
        const folder = folderOf(f.path);
        const sameFolder = twins.filter((x) => folderOf(x.path ?? '') === folder).length > 1;
        label = `${f.name} — ${sameFolder || !folder ? f.path : folder}`;
      }
      const count = f.changed ? `${f.parts}, ${t('chat.context-changed')}` : `${f.parts}`;
      return `${label} (${count})`;
    })
    .join(', ');
}

/** Full paths of the knowledge-base files, one per line (for the tooltip). */
export function contextPaths(files: readonly ContextFile[]): string {
  return files
    .map((f) => f.path)
    .filter((p): p is string => !!p)
    .join('\n');
}
