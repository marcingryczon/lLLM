import type { MarkedExtension, Tokens } from 'marked';
import { escapeHtml, richText } from './rich-text';

interface MathToken extends Tokens.Generic {
  text: string;
  display: boolean;
}

/** The formula, or its source as written when the libraries are not there or it is not valid TeX. */
function renderMath(token: MathToken): string {
  const tex = token.text.trim();
  const html = richText()?.math(tex, token.display);
  if (html) return token.display ? `<div class="math-block">${html}</div>` : html;
  return token.display
    ? `<pre class="math-source">${escapeHtml(token.raw.trim())}</pre>`
    : escapeHtml(token.raw);
}

const BLOCK = /^ {0,3}(?:\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\])[ \t]*(?:\n+|$)/;
const INLINE_DISPLAY = /^(?:\$\$([^$]+?)\$\$|\\\[([\s\S]+?)\\\])/;
const INLINE_PAREN = /^\\\(([\s\S]+?)\\\)/;
/** `$…$`: no space just inside, no digit or letter after — so "$5 i $10" or "$A:$B" stay text. */
const INLINE_DOLLAR =
  /^\$((?:\\[\s\S]|[^\s$\\])(?:(?:\\[\s\S]|[^$\\\n])*?(?:\\[\s\S]|[^\s$\\]))?)\$(?![\p{L}\p{N}$])/u;

/** Words with no sign of a formula: "$100 za sztukę albo 200$". */
function isProse(tex: string): boolean {
  return !/[\\^_=+<>{}]/.test(tex) && /\s/.test(tex) && /\p{L}{3,}/u.test(tex);
}

function token(type: string, raw: string, text: string, display: boolean): MathToken {
  return { type, raw, text, display };
}

/** Formulas in Markdown: `$$…$$`, `\[…\]` (own line), `$…$`, `\(…\)` (in the text). */
export const mathExtension: MarkedExtension = {
  extensions: [
    {
      name: 'mathBlock',
      level: 'block',
      start: (src) => src.match(/^ {0,3}(?:\$\$|\\\[)/m)?.index,
      tokenizer(src) {
        const m = BLOCK.exec(src);
        // A blank line ends a formula: an unclosed `$$` must not swallow the rest of the answer.
        const text = m?.[1] ?? m?.[2];
        if (!m || !text?.trim() || /\n[ \t]*\n/.test(text.trim())) return undefined;
        return token('mathBlock', m[0], text, true);
      },
      renderer: (t) => renderMath(t as MathToken),
    },
    {
      name: 'mathInline',
      level: 'inline',
      start: (src) => src.match(/\$|\\[([]/)?.index,
      tokenizer(src) {
        const display = INLINE_DISPLAY.exec(src);
        if (display) {
          return token('mathInline', display[0], display[1] ?? display[2], true);
        }
        const m = INLINE_PAREN.exec(src) ?? INLINE_DOLLAR.exec(src);
        if (!m || isProse(m[1])) return undefined;
        return token('mathInline', m[0], m[1], false);
      },
      renderer: (t) => renderMath({ ...(t as MathToken) }),
    },
  ],
};
