// latest.json for tauri-plugin-updater (served by the update server next to the installer).

/** The manifest the app reads from Ustawienia → Aktualizacje → "Adres serwera". */
export function manifest({ version, notes = '', date = new Date(), signature, url }) {
  return {
    version,
    notes,
    pub_date: date.toISOString(),
    platforms: { 'windows-x86_64': { signature: signature.trim(), url } },
  };
}

/** Address of `file` in the same folder as latest.json (`base` = that folder or latest.json). */
export function downloadUrl(base, file) {
  let folder = base.trim();
  if (folder.endsWith('.json')) folder = folder.slice(0, folder.lastIndexOf('/') + 1);
  if (!folder.endsWith('/')) folder += '/';
  return new URL(encodeURIComponent(file), new URL(folder)).href;
}

/** The body of the `## <version>` section of a changelog (empty when there is none). */
export function notesFor(changelog, version) {
  const lines = changelog.replace(/\r\n/g, '\n').split('\n');
  const start = lines.findIndex(l => {
    const m = /^##\s+v?(\S+)/.exec(l);
    return m !== null && m[1] === version;
  });
  if (start < 0) return '';
  const rest = lines.slice(start + 1);
  const end = rest.findIndex(l => /^##\s/.test(l));
  return (end < 0 ? rest : rest.slice(0, end)).join('\n').trim();
}
