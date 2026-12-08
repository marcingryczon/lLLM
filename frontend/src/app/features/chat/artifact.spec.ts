import { describe, expect, it } from 'vitest';
import { artifactKind, previewDocument } from './artifact';
import { renderMermaid } from './mermaid';

describe('artifact preview', () => {
  it('knows which block languages it can show', () => {
    expect(artifactKind('HTML')).toBe('html');
    expect(artifactKind(' svg ')).toBe('svg');
    expect(artifactKind('mermaid')).toBe('mermaid');
    expect(artifactKind('js')).toBeNull();
  });

  it('keeps a whole html page as it is', () => {
    const page = '<!DOCTYPE html><html><body><script>1</script></body></html>';
    expect(previewDocument('html', page)).toBe(page);
    expect(previewDocument('html', '<html lang="pl"><p>x</p></html>')).toBe(
      '<html lang="pl"><p>x</p></html>',
    );
  });

  it('wraps an html fragment in a page with utf-8', () => {
    const doc = previewDocument('html', '<button>Kliknij</button>');
    expect(doc.startsWith('<!DOCTYPE html>')).toBe(true);
    expect(doc).toContain('<meta charset="utf-8">');
    expect(doc).toContain('<body><button>Kliknij</button></body>');
  });

  it('centers an svg on a white page and scales it down to fit', () => {
    const doc = previewDocument('svg', '<svg viewBox="0 0 10 10"></svg>');
    expect(doc).toContain('<svg viewBox="0 0 10 10"></svg>');
    expect(doc).toContain('place-items:center');
    expect(doc).toContain('max-width:100%');
    expect(doc).toContain('background:#fff');
  });

  it('draws a mermaid diagram as svg', async () => {
    const svg = await renderMermaid('graph TD\n  A[Start] --> B[Koniec]');
    expect(svg).toContain('<svg');
    expect(svg).toContain('Koniec');
  });

  it('rejects mermaid with a syntax error and leaves nothing behind in the page', async () => {
    const before = document.body.children.length;
    await expect(renderMermaid('graph TD\n  A -->')).rejects.toBeTruthy();
    expect(document.body.children.length).toBe(before);
  });
});
