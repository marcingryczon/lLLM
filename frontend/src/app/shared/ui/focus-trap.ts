/** What can take focus with Tab inside a dialog (visible, enabled, not removed from the tab order). */
const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]):not([type=hidden]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function focusables(root: HTMLElement): HTMLElement[] {
  return [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (el) => el.getClientRects().length > 0,
  );
}

/**
 * Keeps Tab / Shift+Tab inside `root` (a modal dialog): from the last element to the first and
 * back. Call it from the dialog's keydown handler; other keys are left alone.
 */
export function trapTab(e: KeyboardEvent, root: HTMLElement): void {
  if (e.key !== 'Tab') return;
  const items = focusables(root);
  if (!items.length) return;
  e.preventDefault();
  const at = items.indexOf(document.activeElement as HTMLElement);
  const next = e.shiftKey ? (at <= 0 ? items.length - 1 : at - 1) : (at + 1) % items.length;
  items[next].focus();
}

/** The element focused before a dialog opened; `restore()` puts focus back when it still exists. */
export function focusReturn(): { restore(): void } {
  const before = document.activeElement as HTMLElement | null;
  return {
    restore() {
      if (before && before !== document.body && before.isConnected) before.focus();
    },
  };
}
