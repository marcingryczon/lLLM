/**
 * Mermaid diagram -> svg markup. The library is large, so it is loaded only when a
 * diagram is first previewed (its own lazy chunk). `securityLevel: 'strict'` keeps
 * labels as text; the result is shown in the sandboxed artifact frame anyway.
 */
let seq = 0;

export async function renderMermaid(code: string): Promise<string> {
  const { default: mermaid } = await import('mermaid');
  mermaid.initialize({ startOnLoad: false, securityLevel: 'strict', theme: 'default' });
  const id = 'lllm-mermaid-' + ++seq;
  try {
    const { svg } = await mermaid.render(id, code);
    return svg;
  } finally {
    // On a syntax error mermaid leaves its scratch element (and an error drawing) in the page.
    document.getElementById(id)?.remove();
    document.getElementById('d' + id)?.remove();
  }
}
