import { beforeAll, describe, expect, it } from 'vitest';
import { LiveBlocks } from '../features/chat/live-blocks';
import { MarkdownService } from './markdown.service';
import { codeHtml, languageOfFile, loadRichText, MAX_COLORED_CHARS } from './rich-text';

const svc = new MarkdownService();
const doc = (md: string) => new DOMParser().parseFromString(svc.render(md), 'text/html').body;

beforeAll(() => loadRichText());

describe('code colors', () => {
  it('colors a known language and keeps the code itself unchanged', () => {
    const code = doc('```rust\nfn main() { let a = "<b>"; }\n```').querySelector('code')!;
    expect(code.querySelector('.hljs-keyword')?.textContent).toBe('fn');
    expect(code.querySelector('.hljs-string')?.textContent).toBe('"<b>"');
    expect(code.textContent).toBe('fn main() { let a = "<b>"; }');
  });

  it('knows the usual short names', () => {
    for (const lang of ['ts', 'tsx', 'js', 'py', 'sh', 'cs', 'yml', 'html', 'toml', 'ps1', 'bat']) {
      expect(codeHtml('x = 1', lang), lang).toBeTruthy();
    }
    expect(codeHtml('const a = 1;', 'ts')).toContain('hljs-');
  });

  it('an unknown language, no language and very long code stay plain and escaped', () => {
    expect(codeHtml('<i>', 'nieznany')).toBe('&lt;i&gt;');
    expect(codeHtml('let a;', '')).toBe('let a;');
    expect(codeHtml('let a;'.repeat(MAX_COLORED_CHARS / 5), 'js')).not.toContain('hljs-');
  });

  it('reads the language from a file name', () => {
    expect(languageOfFile('D:\\a\\main.rs')).toBe('rs');
    expect(languageOfFile('src/Dockerfile')).toBe('dockerfile');
    expect(languageOfFile('LICENSE')).toBe('');
    expect(languageOfFile('notatki.txt')).toBe('');
  });
});

describe('formulas', () => {
  it('in the text: $…$ and \\(…\\)', () => {
    const body = doc('Wzór $E = mc^2$ oraz \\(a_1 + b\\).');
    expect(body.querySelectorAll('math').length).toBe(2);
    expect(body.querySelector('msup')?.textContent).toBe('c2');
    expect(body.textContent).not.toContain('$');
  });

  it('on their own lines: $$…$$ and \\[…\\], also with a matrix', () => {
    const body = doc(
      'a\n\n$$\n\\frac{1}{2}\n$$\n\nb\n\n\\[\n\\begin{aligned}x&=1\\\\y&=2\\end{aligned}\n\\]\n\nc',
    );
    expect(body.querySelectorAll('.math-block math[display="block"]').length).toBe(2);
    expect(body.querySelector('mfrac')).not.toBeNull();
    expect(body.querySelectorAll('mtr').length).toBe(2);
  });

  it('amounts and shell variables stay text', () => {
    for (const text of [
      'Kosztuje $5 albo $10.',
      'od $5-$10 za sztukę',
      'echo $HOME i $USER',
      'PATH=$A:$B',
      '$100 za sztukę albo 200$',
    ]) {
      const body = doc(text);
      expect(body.querySelector('math'), text).toBeNull();
      expect(body.textContent?.trim(), text).toBe(text);
    }
  });

  it('formulas inside code are code', () => {
    const body = doc('`$a$` i\n\n```\n$$x$$\n```');
    expect(body.querySelector('math')).toBeNull();
    expect(body.textContent).toContain('$$x$$');
  });

  it('wrong TeX shows its source, an unclosed formula does not swallow the answer', () => {
    expect(doc('$$\n\\frac{1\n$$').querySelector('pre')?.textContent).toContain('\\frac{1');
    expect(doc('$$ a\n\n## Dalej\n\ntekst').querySelector('h2')?.textContent).toBe('Dalej');
  });

  it('no inline styles and no links out of a formula', () => {
    const html = svc.render('$$\\href{javascript:alert(1)}{x} + \\color{red}{y}$$ $\\sqrt{x}$');
    expect(html).not.toContain('style=');
    expect(html).not.toMatch(/<[^>]*javascript:/);
  });

  it('a formula still being written ends up the same as the finished answer', () => {
    const md = 'Wstęp\n\n\\[\na = 1\n\\]\n\nkoniec $x^2$ tak\n';
    const live = new LiveBlocks((text) => svc.render(text));
    let parts: string[] = [];
    for (let i = 1; i <= md.length; i++) parts = live.update(md.slice(0, i));
    expect(parts.join('')).toBe(svc.render(md));
  });
});
