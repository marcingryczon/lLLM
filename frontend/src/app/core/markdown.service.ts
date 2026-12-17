import { Injectable } from '@angular/core';
import DOMPurify from 'dompurify';
import { marked } from 'marked';
import { t } from './i18n/i18n';
import { mathExtension } from './markdown-math';
import { codeHtml, escapeHtml } from './rich-text';

const COPY_ICON =
  '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" ' +
  'stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
  '<rect x="9" y="9" width="11" height="11" rx="2"/>' +
  '<path d="M5 15V5a2 2 0 0 1 2-2h10"/></svg>';

/** A fenced block whose closing fence has arrived (`raw` ends with ``` or ~~~ after the code). */
function isClosedFence(raw: string | undefined): boolean {
  if (raw === undefined) return true;
  const lines = raw.trimEnd().split('\n');
  return lines.length > 1 && /^ {0,3}(`{3,}|~{3,})\s*$/.test(lines[lines.length - 1]);
}

const EYE_ICON =
  '<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" ' +
  'stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
  '<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z"/>' +
  '<path d="M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z"/></svg>';

/** `marked` is shared by every instance: the formula rules are added to it once. */
let mathAdded = false;

/** What formulas are made of (MathML from Temml); styles come from `_markdown.scss`, never inline. */
const MATH_TAGS = [
  'math',
  'mrow',
  'mi',
  'mn',
  'mo',
  'ms',
  'mtext',
  'mspace',
  'mfrac',
  'msqrt',
  'mroot',
  'msub',
  'msup',
  'msubsup',
  'munder',
  'mover',
  'munderover',
  'mmultiscripts',
  'mprescripts',
  'mtable',
  'mtr',
  'mtd',
  'mpadded',
  'mphantom',
  'mstyle',
  'menclose',
];
const MATH_ATTRS = [
  'display',
  'displaystyle',
  'scriptlevel',
  'mathvariant',
  'stretchy',
  'symmetric',
  'largeop',
  'movablelimits',
  'fence',
  'form',
  'separator',
  'accent',
  'accentunder',
  'lspace',
  'rspace',
  'minsize',
  'maxsize',
  'linethickness',
  'depth',
  'voffset',
  'columnspan',
  'rowspan',
];

/** Languages whose closed block can be shown in the artifact preview. */
export const PREVIEW_LANGS = ['html', 'svg', 'mermaid'];

/**
 * Markdown -> sanitized HTML.
 * `marked` alone would allow unsafe constructs, so every
 * result is passed through DOMPurify (allow-list based).
 */
@Injectable({ providedIn: 'root' })
export class MarkdownService {
  /**
   * Fenced code block rendered as a panel: a header row with the language
   * badge and a copy button, then the <pre> (mockup contract).
   * An html/svg/mermaid block also gets "Podgląd" — only once its closing fence
   * has arrived (`closed`), so a block still streaming is never previewed half-done.
   */
  private renderCode(code: string, lang?: string, closed = true): string {
    const language = (lang ?? '').trim();
    return (
      '<div class="code-block">' +
      '<div class="code-head">' +
      '<span class="code-lang">' +
      escapeHtml(language) +
      '</span>' +
      (closed && PREVIEW_LANGS.includes(language.toLowerCase())
        ? '<button type="button" class="code-preview" aria-label="' +
          escapeHtml(t('artifact.title')) +
          '">' +
          EYE_ICON +
          escapeHtml(t('artifact.title')) +
          '</button>'
        : '') +
      '<button type="button" class="code-copy" aria-label="' +
      escapeHtml(t('artifact.copy')) +
      '">' +
      COPY_ICON +
      '</button>' +
      '</div>' +
      '<pre><code class="language-' +
      escapeHtml(language) +
      '">' +
      codeHtml(code, language.toLowerCase()) +
      '</code></pre>' +
      '</div>'
    );
  }

  constructor() {
    // Callback renderer captured by reference — marked v18 calls renderers
    // with a token, older versions with (code, lang, sorted).
    const service = this;
    if (!mathAdded) marked.use(mathExtension);
    mathAdded = true;
    marked.use({
      renderer: {
        // Task lists: a sign instead of `<input>`, which the allow-list below does not let through.
        checkbox({ checked }: { checked: boolean }): string {
          return checked ? '☑ ' : '☐ ';
        },
        code(...args: unknown[]): string {
          const first = args[0];
          if (first && typeof first === 'object' && 'text' in first) {
            const t = first as { text?: string; lang?: string; raw?: string };
            return service.renderCode(t.text ?? '', t.lang, isClosedFence(t.raw));
          }
          const text = typeof first === 'string' ? first : String(args[1] ?? '');
          const lang = typeof args[1] === 'string' ? args[1] : undefined;
          return service.renderCode(text, lang);
        },
      },
    });
  }

  render(md: string): string {
    try {
      const html = marked.parse(md) as string;
      const clean = DOMPurify.sanitize(html, {
        ALLOWED_TAGS: [
          'h1',
          'h2',
          'h3',
          'h4',
          'h5',
          'h6',
          'p',
          'br',
          'hr',
          'ul',
          'ol',
          'li',
          'blockquote',
          'pre',
          'code',
          'div',
          'span',
          'button',
          'svg',
          'rect',
          'path',
          'table',
          'thead',
          'tbody',
          'tr',
          'th',
          'td',
          'strong',
          'em',
          'del',
          'a',
          'img',
          ...MATH_TAGS,
        ],
        ALLOWED_ATTR: [
          'href',
          'align',
          'src',
          'alt',
          'title',
          'class',
          'type',
          'aria-label',
          'aria-hidden',
          'viewBox',
          'width',
          'height',
          'fill',
          'stroke',
          'stroke-width',
          'stroke-linecap',
          'stroke-linejoin',
          'd',
          'x',
          'y',
          'rx',
          ...MATH_ATTRS,
        ],
        ALLOW_DATA_ATTR: false,
      });
      return clean;
    } catch {
      return escapeHtml(md);
    }
  }
}
