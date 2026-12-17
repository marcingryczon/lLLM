import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { ArtifactPanelComponent } from './artifact-panel.component';
import { ARTIFACT_ESCAPE } from '../../../core/artifact-escape';

const URL = 'http://artifact.localhost/a1';

test('panel: sandboxed frame with the preview address, kind badge and the note about isolation', async () => {
  await render(ArtifactPanelComponent, { inputs: { kind: 'html', url: URL, error: null } });
  const region = screen.getByRole('region', { name: 'Podgląd artefaktu' });
  const frame = region.querySelector('iframe')!;
  expect(frame.getAttribute('src')).toBe(URL);
  // Scripts run, but the page gets an opaque origin: no access to the app, its storage or IPC.
  expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
  expect(frame.getAttribute('title')).toBe('Podgląd artefaktu');
  expect(frame.getAttribute('referrerpolicy')).toBe('no-referrer');
  expect(region.querySelector('.kind')?.textContent?.trim()).toBe('html');
  expect(region.textContent).toContain('Izolowana ramka');
});

test('panel: a foreign address is never loaded', async () => {
  await render(ArtifactPanelComponent, {
    inputs: { kind: 'html', url: 'https://example.com/', error: null },
  });
  expect(screen.getByRole('region').querySelector('iframe')).toBeNull();
});

test('panel: an error is shown instead of the frame; copying still works', async () => {
  const copy = vi.fn();
  await render(ArtifactPanelComponent, {
    inputs: { kind: 'mermaid', url: null, error: 'Parse error on line 2' },
    on: { copy },
  });
  const region = screen.getByRole('region');
  expect(region.querySelector('iframe')).toBeNull();
  expect(screen.getByRole('alert').textContent).toContain(
    'Nie udało się narysować diagramu: Parse error on line 2',
  );
  screen.getByRole('button', { name: 'Kopiuj kod' }).click();
  expect(copy).toHaveBeenCalled();
});

test('panel: buttons emit, Esc closes, focus starts on the panel', async () => {
  const reload = vi.fn();
  const save = vi.fn();
  const closed = vi.fn();
  await render(ArtifactPanelComponent, {
    inputs: { kind: 'svg', url: URL, error: null },
    on: { reload, save, closed },
  });
  const region = screen.getByRole('region');
  await waitFor(() => expect(document.activeElement).toBe(region));
  screen.getByRole('button', { name: 'Odśwież' }).click();
  screen.getByRole('button', { name: 'Zapisz plik' }).click();
  expect(reload).toHaveBeenCalled();
  expect(save).toHaveBeenCalled();
  const esc = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
  region.dispatchEvent(esc);
  expect(closed).toHaveBeenCalledTimes(1);
  // Esc is used up here, so the chat does not also stop a running reply.
  expect(esc.defaultPrevented).toBe(true);
  screen.getByRole('button', { name: 'Zamknij podgląd' }).click();
  expect(closed).toHaveBeenCalledTimes(2);
});

test('panel: Esc naciśnięty wewnątrz podglądu też go zamyka, cudza wiadomość nie', async () => {
  const closed = vi.fn();
  await render(ArtifactPanelComponent, {
    inputs: { kind: 'html', url: URL, error: null },
    on: { closed },
  });
  const frame = screen.getByRole('region').querySelector('iframe')!;
  const send = (data: unknown, source: Window | null) =>
    window.dispatchEvent(new MessageEvent('message', { data, source }));
  send(ARTIFACT_ESCAPE, window);
  send('co innego', frame.contentWindow);
  expect(closed).not.toHaveBeenCalled();
  send(ARTIFACT_ESCAPE, frame.contentWindow);
  expect(closed).toHaveBeenCalledTimes(1);
});
