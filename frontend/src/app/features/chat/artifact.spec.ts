import { describe, expect, it } from 'vitest';
import { artifactKind, previewDocument } from './artifact';
import { renderMermaid } from './mermaid';
import { ARTIFACT_ESCAPE } from '../../core/artifact-escape';

describe('artifact preview', () => {
  it('knows which block languages it can show', () => {
    expect(artifactKind('HTML')).toBe('html');
    expect(artifactKind(' svg ')).toBe('svg');
    expect(artifactKind('mermaid')).toBe('mermaid');
    expect(artifactKind('js')).toBeNull();
  });

  it('keeps a whole html page as it is', () => {
    const page = '<!DOCTYPE html><html><body><script>1</script></body></html>';
    expect(previewDocument('html', page).startsWith(page)).toBe(true);
    const other = '<html lang="pl"><p>x</p></html>';
    expect(previewDocument('html', other).startsWith(other)).toBe(true);
  });

  it('every page tells the app about Esc pressed inside it', async () => {
    const pages = [
      previewDocument('html', '<!DOCTYPE html><html><body><p>x</p></body></html>'),
      previewDocument('html', '<p>x</p>'),
      previewDocument('svg', '<svg></svg>'),
    ];
    for (const page of pages) {
      const frame = document.createElement('iframe');
      frame.setAttribute('sandbox', 'allow-scripts allow-same-origin');
      const heard = new Promise((resolve) =>
        window.addEventListener('message', (e) => resolve(e.data), { once: true }),
      );
      await new Promise((resolve) => {
        frame.onload = resolve;
        frame.srcdoc = page;
        document.body.append(frame);
      });
      frame.contentDocument!.body.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
      );
      expect(await heard).toBe(ARTIFACT_ESCAPE);
      const click = new MouseEvent('contextmenu', { bubbles: true, cancelable: true });
      frame.contentDocument!.body.dispatchEvent(click);
      expect(click.defaultPrevented, 'no "Reload / Save as" menu in the preview').toBe(true);
      frame.remove();
    }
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
