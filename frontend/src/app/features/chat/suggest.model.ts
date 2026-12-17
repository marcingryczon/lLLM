import { signal } from '@angular/core';
import type { AppState } from '../../core/app-state';
import { t } from '../../core/i18n/i18n';
import type { TauriService } from '../../core/tauri.service';
import type { ProjectModel } from './project.model';
import { activeToken, kitPrompts, matchPrompts, SuggestToken, withBuiltins } from './suggest';

/** The open "@" / "/" list: what it replaces, the options and the text shown when there are none. */
export interface Suggestions {
  token: SuggestToken;
  items: { label: string; detail: string; value: string }[];
  empty: string;
}

/** The list above the message box for the word under the caret. */
export class SuggestModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
    private readonly project: ProjectModel,
    /** Tab on the option with this index. */
    private readonly picked: (index: number) => void,
  ) {}

  /** "@" file / "/" prompt list above the composer (null = closed). */
  readonly shown = signal<Suggestions | null>(null);
  readonly index = signal(0);
  /** Ignores file lists that arrive after the user typed on. */
  private seq = 0;

  /** Opens, filters or closes the "@" / "/" list for the word under the caret. */
  update(text: string, caret: number): void {
    const seq = ++this.seq;
    const token = activeToken(text, caret);
    if (!token) {
      this.shown.set(null);
      return;
    }
    if (token.kind === '/') {
      const init = { name: 'init', text: t('chat.init-prompt'), detail: t('chat.init-detail') };
      const show = () => {
        const others = [...kitPrompts(this.project.kit()), init];
        const prompts = withBuiltins(this.state.settings()?.prompts ?? [], others);
        const items = matchPrompts(prompts, token.query).map((p) => ({
          label: '/' + p.name,
          detail: p.detail ?? p.text,
          value: p.text,
        }));
        this.show({ token, items, empty: t('chat.suggest-no-prompts') });
      };
      show();
      // The list opens with what is known; files added since then join it (read on the bare "/").
      if (!token.query) {
        const before = JSON.stringify(this.project.kit());
        void this.project.refreshKit().then(() => {
          const open = seq === this.seq && this.shown();
          if (open && JSON.stringify(this.project.kit()) !== before) show();
        });
      }
      return;
    }
    const dirs = this.state.folders();
    if (!dirs.length) {
      this.show({ token, items: [], empty: t('chat.suggest-no-project') });
      return;
    }
    this.tauri.projectFiles(dirs, token.query).then(
      (files) => {
        if (seq !== this.seq) return;
        const items = files.map((f) => ({ label: f, detail: '', value: f }));
        this.show({ token, items, empty: t('chat.suggest-no-files') });
      },
      () => seq === this.seq && this.shown.set(null),
    );
  }

  private show(s: Suggestions): void {
    this.shown.set(s);
    this.index.set(0);
  }

  /** ↑↓ move, Tab picks, Esc closes (Enter is handled in onEnter). */
  onKey(event: KeyboardEvent): void {
    const s = this.shown();
    if (!s) return;
    const n = s.items.length;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.shown.set(null);
    } else if (event.key === 'ArrowDown' && n) {
      event.preventDefault();
      this.index.set((this.index() + 1) % n);
    } else if (event.key === 'ArrowUp' && n) {
      event.preventDefault();
      this.index.set((this.index() - 1 + n) % n);
    } else if (event.key === 'Tab' && n) {
      event.preventDefault();
      this.picked(this.index());
    }
  }
}
