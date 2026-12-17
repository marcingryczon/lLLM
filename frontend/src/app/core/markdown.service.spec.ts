import { describe, expect, it, test } from 'vitest';
import { MarkdownService } from './markdown.service';

describe('MarkdownService', () => {
  const svc = new MarkdownService();

  it('renders code blocks with a language class', () => {
    const html = svc.render('przed\n```rust\nfn main() {}\n```\npo');
    expect(html).toContain('<pre');
    expect(html).toContain('language-rust');
    // colored words are separate elements once the code colors are loaded
    const doc = new DOMParser().parseFromString(html, 'text/html');
    expect(doc.querySelector('code')?.textContent).toContain('fn main() {}');
  });

  it('turns headings and bold into html', () => {
    const html = svc.render('# Tittle\n**bold**');
    expect(html).toContain('<h1');
    expect(html).toContain('<strong>bold</strong>');
  });

  it('sanitizes scripts out of html blocks', () => {
    const html = svc.render('ok\n\n<script>alert(1)</' + 'script>\n\nend');
    expect(html).not.toContain('<script');
    expect(html).toContain('ok');
  });

  it('sanitizes javascript: hrefs', () => {
    const html = svc.render('[x](javascript:alert(1))');
    expect(html).not.toContain('javascript:');
  });

  it('html, svg and mermaid blocks get a "Podgląd" button, other languages do not', () => {
    const doc = (md: string) => new DOMParser().parseFromString(svc.render(md), 'text/html').body;
    for (const lang of ['html', 'HTML', 'svg', 'mermaid']) {
      const btn = doc('```' + lang + '\n<p>x</p>\n```').querySelector('button.code-preview');
      expect(btn, lang).not.toBeNull();
      expect(btn?.getAttribute('aria-label')).toBe('Podgląd');
      expect(btn?.textContent).toContain('Podgląd');
    }
    expect(doc('```js\nlet a;\n```').querySelector('button.code-preview')).toBeNull();
    // An unclosed fence (still streaming) has no language yet, so no preview.
    expect(doc('```html\n<p>x').querySelector('button.code-preview')).toBeNull();
  });

  it('leaves an empty string as empty', () => {
    expect(svc.render('')).toBe('');
  });

  it('code blocks carry a language badge and a copy button (mockup contract)', () => {
    const html = svc.render('```\nSELECT 1;\n```\n```rust\nlet x = 7;\n```');
    const el = new DOMParser().parseFromString(html, 'text/html').body;
    // Language badge target for the header bar (empty when no language).
    expect(el.querySelector('.code-lang')).not.toBeNull();
    const rustBadge = Array.from(el.querySelectorAll('.code-lang')).find(
      (b) => b.textContent?.trim().toLowerCase() === 'rust',
    );
    expect(rustBadge).toBeTruthy();
    // One copy button per fenced block; aria-label drives the tooltip/state.
    const buttons = el.querySelectorAll('button.code-copy');
    expect(buttons.length).toBe(2);
    for (const b of Array.from(buttons)) {
      expect(b.getAttribute('aria-label')).toMatch(/Kopiuj/i);
    }
  });
});

test('lista zadań pokazuje, co zrobione, a kolumny tabeli zachowują wyrównanie', () => {
  const md = new MarkdownService();
  const tasks = md.render('- [x] gotowe\n- [ ] w planie');
  expect(tasks).toContain('☑');
  expect(tasks).toContain('☐');
  expect(tasks).not.toContain('<input');
  expect(md.render('| a | b |\n|---|--:|\n| x | 12 |')).toContain('<td align="right">12</td>');
});
