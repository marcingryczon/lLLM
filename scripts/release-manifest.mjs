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
