import { modKey } from './platform';
import { Injectable, inject, signal } from '@angular/core';
import { copyText } from './clipboard';
import { TauriService } from './tauri.service';
import { t } from './i18n/i18n';

export interface MenuItem {
  label: string;
  /** Path of a 24×24 line icon (`MENU_ICONS`). */
  icon?: string;
  /** Keyboard shortcut of the same action, shown at the end of the row. */
  hint?: string;
  danger?: boolean;
  disabled?: boolean;
  run: () => unknown;
}
/** `null` = a separator. */
export type MenuEntry = MenuItem | null;

export interface OpenMenu {
  x: number;
  y: number;
  entries: MenuEntry[];
}

export const MENU_ICONS = {
  speak: 'M11 5 6 9H2v6h4l5 4zM15.5 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14',
  open: 'M15 3h6v6M10 14 21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6',
  beside: 'M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM12 3v18',
  edit: 'M12 20h9M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4z',
  pin: 'M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z',
  save: 'M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3',
  folder:
    'M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z',
  terminal: 'm4 17 6-6-6-6M12 19h8',
  remove: 'M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6',
  close: 'M18 6 6 18M6 6l12 12',
  copy: 'M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2zM4 16a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2',
  cut: 'M6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM20 4 8.12 15.88M14.47 14.48 20 20M8.12 8.12 12 12',
  paste:
    'M9 2h6a1 1 0 0 1 1 1v2a1 1 0 0 1-1 1H9a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1zM16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2',
  selectAll: 'M4 7V4h16v3M9 20h6M12 4v16',
  preview: 'M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z',
  retry: 'M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5',
  fork: 'M6 3v12M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 9a9 9 0 0 1-9 9',
  inspect: 'm16 18 6-6-6-6M8 6l-6 6 6 6',
  settings: 'M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6',
} as const;

type Field = HTMLInputElement | HTMLTextAreaElement;

/** Inputs one writes text in (not checkboxes, sliders, file pickers…). */
const TEXT_INPUTS = ['text', 'search', 'url', 'tel', 'email', 'password', 'number'];

function textField(target: Element): Field | null {
  const field = target.closest<Field>('input, textarea');
  if (!field || field.disabled) return null;
  return field instanceof HTMLTextAreaElement || TEXT_INPUTS.includes(field.type) ? field : null;
}

/** The selected text when the click landed in it (a selection elsewhere is not meant). */
function selectionAt(target: Element): string {
  const selection = window.getSelection();
  const text = selection?.toString().trim() ? selection.toString() : '';
  return text && selection?.containsNode(target, true) ? text : '';
}

/** Only separators that really separate something. */
function tidy(entries: MenuEntry[]): MenuEntry[] {
  const kept = entries.filter((e, i) => e !== null || (i > 0 && entries[i - 1] !== null));
  return kept.at(-1) === null ? kept.slice(0, -1) : kept;
}

/**
 * Right-click menus of the whole app (also the menu key and Shift+F10). The browser's own menu
 * ("Reload", "Print", "Save as…") never shows: a component passes the actions of what was clicked
 * to `openAt`, which adds what fits the spot — the selected text, a link, a code block; text fields
 * get cut/copy/paste. A place with nothing to offer shows no menu at all. Shift+right-click in a
 * text field leaves the browser's menu (spelling suggestions).
 */
@Injectable({ providedIn: 'root' })
export class ContextMenuService {
  private readonly tauri = inject(TauriService);
  readonly menu = signal<OpenMenu | null>(null);
  private opener: HTMLElement | null = null;

  openAt(event: MouseEvent, own: MenuEntry[] = []): void {
    const target = event.target;
    if (event.defaultPrevented || !(target instanceof Element)) return;
    const field = textField(target);
    if (field && event.shiftKey) return;
    event.preventDefault();
    const entries = tidy(
      field ? this.fieldEntries(field) : [...this.spotEntries(target), null, ...own],
    );
    if (!entries.length) {
      this.menu.set(null);
      return;
    }
    // The keyboard has no pointer: the menu opens at the focused element.
    const box = target.getBoundingClientRect();
    const byKey = !event.clientX && !event.clientY;
    this.opener = document.activeElement as HTMLElement | null;
    this.menu.set({
      x: byKey ? box.left + 8 : event.clientX,
      y: byKey ? box.bottom : event.clientY,
      entries,
    });
  }

  /** Focus goes back where it was, then the picked action runs (it may move the focus itself). */
  close(picked?: MenuItem): void {
    if (!this.menu()) return;
    this.menu.set(null);
    this.opener?.focus({ preventScroll: true });
    this.opener = null;
    picked?.run();
  }

  private spotEntries(target: Element): MenuEntry[] {
    const entries: MenuEntry[] = [];
    const selected = selectionAt(target);
    if (selected)
      entries.push({
        label: t('menu.copy'),
        icon: MENU_ICONS.copy,
        hint: `${modKey()}+C`,
        run: () => copyText(selected),
      });
    const url =
      target.closest<HTMLAnchorElement>('a[href]')?.href ??
      target.closest<HTMLElement>('[data-url]')?.dataset['url'];
    if (url && /^https?:/i.test(url))
      entries.push(
        {
          label: t('menu.open-link'),
          icon: MENU_ICONS.open,
          run: () => this.tauri.openUrl(url).catch(() => undefined),
        },
        { label: t('menu.copy-link'), icon: MENU_ICONS.copy, run: () => copyText(url) },
      );
    const pre = target.closest('.code-block')?.querySelector('pre') ?? target.closest('pre');
    const code = pre?.textContent ?? '';
    if (code.trim()) {
      entries.push({
        label: t('menu.copy-code'),
        icon: MENU_ICONS.copy,
        run: () => copyText(code),
      });
      const preview = target
        .closest('.code-block')
        ?.querySelector<HTMLButtonElement>('button.code-preview');
      if (preview)
        entries.push({
          label: t('menu.preview'),
          icon: MENU_ICONS.preview,
          run: () => preview.click(),
        });
    }
    return entries;
  }

  private fieldEntries(field: Field): MenuEntry[] {
    const chosen = field.selectionStart === null || field.selectionStart !== field.selectionEnd;
    const secret = field.type === 'password';
    const entries: MenuEntry[] = [];
    if (!field.readOnly && !secret)
      entries.push({
        label: t('menu.cut'),
        icon: MENU_ICONS.cut,
        hint: `${modKey()}+X`,
        disabled: !chosen || !field.value,
        run: () => document.execCommand('cut'),
      });
    if (!secret)
      entries.push({
        label: t('menu.copy'),
        icon: MENU_ICONS.copy,
        hint: `${modKey()}+C`,
        disabled: !chosen || !field.value,
        run: () => document.execCommand('copy'),
      });
    if (!field.readOnly)
      entries.push({
        label: t('menu.paste'),
        icon: MENU_ICONS.paste,
        hint: `${modKey()}+V`,
        run: () => this.paste(field),
      });
    entries.push(null, {
      label: t('menu.select-all'),
      icon: MENU_ICONS.selectAll,
      hint: `${modKey()}+A`,
      disabled: !field.value,
      run: () => {
        field.focus();
        field.select();
      },
    });
    // Right-clicking a field focuses it; from the keyboard it already is.
    field.focus();
    return entries;
  }

  /** Like Ctrl+V: the field's own paste handler goes first (the composer takes pictures). */
  private async paste(field: Field): Promise<void> {
    const data = new DataTransfer();
    try {
      for (const item of await navigator.clipboard.read()) {
        const image = item.types.find((type) => type.startsWith('image/'));
        if (image)
          data.items.add(new File([await item.getType(image)], 'image.png', { type: image }));
        else if (item.types.includes('text/plain'))
          data.setData('text/plain', await (await item.getType('text/plain')).text());
      }
    } catch {
      return; // the clipboard cannot be read now (another program holds it)
    }
    field.focus();
    const event = new ClipboardEvent('paste', {
      clipboardData: data,
      bubbles: true,
      cancelable: true,
    });
    const text = data.getData('text/plain');
    // `insertText` keeps Ctrl+Z working and tells the form about the change.
    if (field.dispatchEvent(event) && text) document.execCommand('insertText', false, text);
  }
}
