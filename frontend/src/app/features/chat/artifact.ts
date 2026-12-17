/** Artifact preview: which code blocks can be shown and the page the sandboxed frame gets. */

import { ARTIFACT_ESCAPE } from '../../core/artifact-escape';

export type ArtifactKind = 'html' | 'svg' | 'mermaid';

/** Kind of a code block by its language badge (`null` = no preview). */
export function artifactKind(lang: string): ArtifactKind | null {
  const l = lang.trim().toLowerCase();
  return l === 'html' || l === 'svg' || l === 'mermaid' ? l : null;
}

const HEAD =
  '<!DOCTYPE html><html><head><meta charset="utf-8">' +
  '<meta name="viewport" content="width=device-width, initial-scale=1">';

/** A drawing (svg markup) centered on a white page, scaled down to fit. */
const IMAGE_STYLE =
  '<style>html,body{margin:0;height:100%}' +
  'body{display:grid;place-items:center;background:#fff;padding:16px;box-sizing:border-box}' +
  'svg{max-width:100%;max-height:100%;height:auto}</style>';

/**
 * Esc inside the frame reaches the app, unless the page used the key itself; the browser's
 * right-click menu shows only where it helps (selected text, a field).
 */
const FRAME_SCRIPT =
  '<script>addEventListener("keydown",function(e){if(e.key==="Escape"&&!e.defaultPrevented)' +
  `parent.postMessage("${ARTIFACT_ESCAPE}","*")});` +
  'addEventListener("contextmenu",function(e){if(!String(getSelection())&&' +
  '!(e.target.closest&&e.target.closest("input,textarea,[contenteditable]")))e.preventDefault()})' +
  '</script>';

/**
 * The page for the frame: a whole HTML page stays as written (plus our script), a fragment gets
 * a page around it; `svg` and `mermaid` (already drawn to svg) are shown as an image.
 */
export function previewDocument(kind: ArtifactKind, body: string): string {
  if (kind === 'html') {
    if (/^\s*(<!doctype\s|<html[\s>])/i.test(body)) return body + FRAME_SCRIPT;
    return HEAD + '</head><body>' + body + '</body></html>' + FRAME_SCRIPT;
  }
  return HEAD + IMAGE_STYLE + '</head><body>' + body + '</body></html>' + FRAME_SCRIPT;
}
