// The `bundle` settings `npm run installer` merges over tauri.conf.json.
// `--user` builds the working installer: per-user, no UAC prompt, installs to %LOCALAPPDATA%\lLLM.

export function bundleOverrides({ signed, codeSigning, user }) {
  const windows = { ...(codeSigning ?? {}), ...(user ? { nsis: { installMode: 'currentUser' } } : {}) };
  return {
    ...(signed ? {} : { createUpdaterArtifacts: false }),
    ...(Object.keys(windows).length ? { windows } : {}),
  };
}

/** File name of the per-user installer, kept apart from the per-machine one. */
export function userSetupName(file) {
  return file.replace(/-setup\.exe$/, '-setup-user.exe');
}
