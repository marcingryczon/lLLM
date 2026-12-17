import { signal } from '@angular/core';
import type { AppState } from '../../core/app-state';
import { copyText } from '../../core/clipboard';
import { t } from '../../core/i18n/i18n';
import type { TauriService } from '../../core/tauri.service';
import { ArtifactKind, previewDocument } from './artifact';
import { renderMermaid } from './mermaid';

/** "Podgląd" of an html/svg/mermaid block in the panel beside the chat. */
export class ArtifactModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
  ) {}

  /** Artifact preview beside the chat (closed on session change). */
  readonly shown = signal<{
    kind: ArtifactKind;
    code: string;
    url: string | null;
    error: string | null;
  } | null>(null);
  /** "Podgląd" button that opened the preview: focus goes back to it on close. */
  opener: HTMLElement | null = null;
  /** Ignores a slow preview that finished after another was opened. */
  private seq = 0;

  /** Builds the preview page (Mermaid drawn first) and hands it to the sandboxed frame. */
  async open(kind: ArtifactKind, code: string): Promise<void> {
    const seq = ++this.seq;
    this.shown.set({ kind, code, url: null, error: null });
    let url: string | null = null;
    let error: string | null = null;
    try {
      const body = kind === 'mermaid' ? await renderMermaid(code) : code;
      url = await this.tauri.putArtifact(previewDocument(kind, body));
    } catch (e) {
      error =
        (e instanceof Error ? e.message : String(e)).split(/\r?\n/)[0] || t('chat.unknown-error');
    }
    if (seq === this.seq && this.shown()?.code === code) this.shown.set({ kind, code, url, error });
  }

  reload(): void {
    const a = this.shown();
    if (a) void this.open(a.kind, a.code);
  }

  copy(): void {
    const a = this.shown();
    if (a) void copyText(a.code);
  }

  save(): void {
    const a = this.shown();
    if (!a) return;
    this.tauri.saveArtifact(a.kind, a.code).catch((e) => this.state.setError(String(e)));
  }

  close(): void {
    this.shown.set(null);
    this.seq++;
    const opener = this.opener;
    this.opener = null;
    if (opener?.isConnected) opener.focus();
  }
}
