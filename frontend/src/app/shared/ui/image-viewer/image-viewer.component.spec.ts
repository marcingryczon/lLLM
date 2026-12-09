import { Component, signal } from '@angular/core';
import { expect, test } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { ImageViewerComponent } from './image-viewer.component';

@Component({
  imports: [ImageViewerComponent],
  template: `
    <button type="button" (click)="open.set(true)">Miniatura</button>
    @if (open()) {
      <app-image-viewer
        src="data:image/png;base64,AAAA"
        name="kot.png"
        (closed)="open.set(false)"
      />
    }
  `,
})
class HostComponent {
  readonly open = signal(false);
}

async function opened() {
  await render(HostComponent);
  const opener = screen.getByRole('button', { name: 'Miniatura' });
  opener.focus();
  opener.click();
  await screen.findByRole('dialog');
  return opener;
}

test('podgląd pokazuje obraz w oknie dialogowym z nazwą pliku', async () => {
  await opened();
  const dialog = screen.getByRole('dialog', { name: 'kot.png' });
  expect(dialog.getAttribute('aria-modal')).toBe('true');
  const img = dialog.querySelector('img') as HTMLImageElement;
  expect(img.src).toContain('data:image/png');
  expect(img.alt).toBe('kot.png');
});

test('Esc zamyka podgląd, a fokus wraca na miniaturę', async () => {
  const opener = await opened();
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(document.activeElement).toBe(opener);
});

test('✕ i kliknięcie tła zamykają podgląd, kliknięcie obrazu nie', async () => {
  await opened();
  (document.querySelector('.stage img') as HTMLElement).click();
  expect(screen.queryByRole('dialog')).toBeTruthy();
  (document.querySelector('.backdrop') as HTMLElement).click();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

  screen.getByRole('button', { name: 'Miniatura' }).click();
  await screen.findByRole('dialog');
  screen.getByRole('button', { name: 'Zamknij' }).click();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
});

test('Tab zostaje w oknie podglądu', async () => {
  await opened();
  const close = screen.getByRole('button', { name: 'Zamknij' });
  expect(document.activeElement).toBe(close);
  document.activeElement!.dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }),
  );
  expect(document.activeElement).toBe(close);
});
