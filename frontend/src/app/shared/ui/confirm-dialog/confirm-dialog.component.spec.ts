import { Component, signal } from '@angular/core';
import { expect, test } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { ConfirmDialogComponent } from './confirm-dialog.component';

@Component({
  imports: [ConfirmDialogComponent],
  template: `
    <button type="button" (click)="open.set(true)">Usuń</button>
    @if (open()) {
      <app-confirm-dialog
        title="Usunąć?"
        message="Na pewno?"
        confirmLabel="Usuń na zawsze"
        (confirm)="open.set(false)"
        (cancel)="open.set(false)"
      />
    }
  `,
})
class HostComponent {
  readonly open = signal(false);
}

function tab(shift = false) {
  document.activeElement!.dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Tab', shiftKey: shift, bubbles: true, cancelable: true }),
  );
}

test('okno potwierdzenia: fokus na „Anuluj”, Tab nie wychodzi z okna, po zamknięciu fokus wraca na przycisk', async () => {
  await render(HostComponent);
  const opener = screen.getByRole('button', { name: 'Usuń' });
  opener.focus();
  opener.click();
  const cancel = await screen.findByRole('button', { name: 'Anuluj' });
  const confirm = screen.getByRole('button', { name: 'Usuń na zawsze' });
  await waitFor(() => expect(document.activeElement, 'the safe choice first').toBe(cancel));
  tab();
  expect(document.activeElement).toBe(confirm);
  tab();
  expect(document.activeElement, 'wraps inside the dialog').toBe(cancel);
  tab(true);
  expect(document.activeElement).toBe(confirm);

  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(document.activeElement, 'focus goes back to what opened it').toBe(opener);
});
