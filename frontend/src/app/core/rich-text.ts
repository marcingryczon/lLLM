/**
 * Code colors (highlight.js) and formulas (Temml → MathML). Both libraries come in one lazy chunk,
 * loaded together with the chat (`app.routes.ts`), so the app's shell starts without them.
 * Until it is loaded, or when it fails, code and formulas show as plain text.
 */
export interface RichText {
  /** Code as HTML with `hljs-*` spans; `null` = the language is unknown. */
  highlight(code: string, language: string): string | null;
  /** A formula as MathML; `null` = it is not valid TeX. */
  math(tex: string, display: boolean): string | null;
}

let rich: RichText | null = null;

export const richText = (): RichText | null => rich;

export async function loadRichText(): Promise<void> {
  rich ??= (await import('./rich-text-libs')).libs;
}

/** Longer code stays plain: coloring it would hold up the window. */
export const MAX_COLORED_CHARS = 100_000;

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

/** Code as safe HTML, colored when its language is known. */
export function codeHtml(code: string, language: string): string {
  const colored =
    language && code.length <= MAX_COLORED_CHARS ? rich?.highlight(code, language) : null;
  return colored ?? escapeHtml(code);
}

/** Names highlight.js does not know as languages, by the file's extension or whole name. */
const FILE_LANGUAGES: Record<string, string> = {
  dockerfile: 'dockerfile',
  makefile: 'makefile',
  mts: 'typescript',
  cts: 'typescript',
  svelte: 'xml',
  vue: 'xml',
  csproj: 'xml',
  lock: '',
  txt: '',
};

/** Language of a file by its name (`""` = none). */
export function languageOfFile(path: string): string {
  const name = path.split(/[\\/]/).at(-1)?.toLowerCase() ?? '';
  const key = name.includes('.') ? name.slice(name.lastIndexOf('.') + 1) : name;
  return FILE_LANGUAGES[key] ?? (name.includes('.') ? key : '');
}
