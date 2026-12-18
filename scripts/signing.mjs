// Code signing of the Windows build (lLLM.exe, the installer and the uninstaller) by Tauri, chosen
// with environment variables so no certificate detail lands in the repository:
//   LLLM_SIGN_THUMBPRINT — a certificate in the Windows certificate store (signtool), or
//   LLLM_SIGN_COMMAND    — any command that signs the file given as %1 (a cloud signing service,
//                          a hardware token); it wins over the thumbprint.
// Neither set = no signature, as before. How to get a certificate: docs/DEVELOPMENT.md,
// "Podpis instalatora". `timestampUrl` stays in tauri.conf.json.

/** The `bundle.windows` settings to merge into the build, or null for an unsigned build. */
export function windowsSigning(env) {
  const command = env.LLLM_SIGN_COMMAND?.trim();
  if (command) {
    if (!command.includes('%1'))
      throw new Error('LLLM_SIGN_COMMAND musi zawierać %1 (podpisywany plik).');
    return { signCommand: command };
  }
  const thumbprint = env.LLLM_SIGN_THUMBPRINT?.replace(/[\s:]/g, '').toUpperCase();
  return thumbprint ? { certificateThumbprint: thumbprint, digestAlgorithm: 'sha256' } : null;
}
