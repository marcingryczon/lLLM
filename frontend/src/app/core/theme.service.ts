import { Injectable } from '@angular/core';

export type Theme = 'dark' | 'light' | 'system';

const KEY = 'lllm.theme';
/** Key used before the rename to lLLM; still read so the saved theme survives. */
const OLD_KEY = 'llm.theme';

/**
 * Applies and persists the UI theme. The resolution order is
 * explicit choice -> stored preference -> OS preference.
 */
@Injectable({ providedIn: 'root' })
export class ThemeService {
  private onChange: ((theme: string) => void) | null = null;

  init(): void {
    this.apply(this.resolve(this.storedTheme()));
    window.matchMedia?.('(prefers-color-scheme: light)').addEventListener(
      'change',
      () => {
        if (this.storedTheme() === null) {
          this.apply(this.resolve(null));
        }
      },
    );
  }

  register(notify: (theme: string) => void): void {
    this.onChange = notify;
    notify(this.current());
  }

  set(theme: Theme): void {
    try {
      localStorage.setItem(KEY, theme);
    } catch {
      /* headless or blocked storage */
    }
    // 'system' must reach apply() un-resolved so the override attribute is
    // removed — resolve() would always coerce it to a concrete theme.
    this.apply(theme);
  }

  /** The currently applied theme (after system resolution). */
  current(): string {
    return document.documentElement.dataset['theme'] ?? 'dark';
  }

  private storedTheme(): Theme | null {
    try {
      const v = localStorage.getItem(KEY) ?? localStorage.getItem(OLD_KEY);
      return v === 'dark' || v === 'light' || v === 'system' ? v : null;
    } catch {
      return null;
    }
  }

  private resolve(stored: Theme | null): Theme {
    if (stored === 'dark' || stored === 'light') return stored;
    const light = window.matchMedia?.('(prefers-color-scheme: light)').matches;
    return light ? 'light' : 'dark';
  }

  private apply(theme: Theme): void {
    if (theme === 'system') {
      document.documentElement.removeAttribute('data-theme');
    } else {
      document.documentElement.setAttribute('data-theme', theme);
    }
    this.onChange?.(document.documentElement.dataset['theme'] ?? theme);
  }
}
