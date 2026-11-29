import { Injectable } from '@angular/core';
import DOMPurify from 'dompurify';
import { marked } from 'marked';

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

const COPY_ICON =
  '<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" ' +
  'stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
  '<rect x="9" y="9" width="11" height="11" rx="2"/>' +
  '<path d="M5 15V5a2 2 0 0 1 2-2h10"/></svg>';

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
   * For an unclosed fence `marked` reports lang '', so the badge stays empty.
   */
  private renderCode(code: string, lang?: string): string {
    const language = (lang ?? '').trim();
    return (
      '<div class="code-block">' +
      '<div class="code-head">' +
      '<span class="code-lang">' + escapeHtml(language) + '</span>' +
      '<button type="button" class="code-copy" aria-label="Kopiuj kod">' +
      COPY_ICON +
      '</button>' +
      '</div>' +
      '<pre><code class="language-' + escapeHtml(language) + '">' + escapeHtml(code) + '</code></pre>' +
      '</div>'
    );
  }

  constructor() {
    // Callback renderer captured by reference — marked v18 calls renderers
    // with a token, older versions with (code, lang, sorted).
    const service = this;
    marked.use({
      renderer: {
        code(...args: unknown[]): string {
          const first = args[0];
          if (first && typeof first === 'object' && 'text' in first) {
            const t = first as { text?: string; lang?: string };
            return service.renderCode(t.text ?? '', t.lang);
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
          'h1', 'h2', 'h3', 'h4', 'h5', 'h6',
          'p', 'br', 'hr',
          'ul', 'ol', 'li',
          'blockquote',
          'pre', 'code',
          'div', 'span', 'button',
          'svg', 'rect', 'path',
          'table', 'thead', 'tbody', 'tr', 'th', 'td',
          'strong', 'em', 'del',
          'a',
          'img',
        ],
        ALLOWED_ATTR: [
          'href', 'src', 'alt', 'title', 'class',
          'type', 'aria-label', 'aria-hidden',
          'viewBox', 'width', 'height', 'fill', 'stroke', 'stroke-width',
          'stroke-linecap', 'stroke-linejoin', 'd', 'x', 'y', 'rx',
        ],
        ALLOW_DATA_ATTR: false,
      });
      return clean;
    } catch {
      return escapeHtml(md);
    }
  }
}
