import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { QuickAskComponent } from './quick-ask.component';
import { TauriService } from '../../core/tauri.service';
import type { AppSettings } from '../../core/types';

function quickTauri() {
  const tauri = new TauriService();
  tauri.getSettings = () =>
    Promise.resolve({ model: 'qwen3-coder-30b', theme: 'dark' } as AppSettings);
  tauri.quickAsk = vi.fn(() => Promise.resolve());
  tauri.hideQuickAsk = vi.fn(() => Promise.resolve());
  return tauri;
}

const key = (el: Element, k: string, init: KeyboardEventInit = {}) =>
  el.dispatchEvent(
    new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init }),
  );

test('pole ma fokus, pokazuje model; Enter wysyła pytanie do głównego okna i czyści pole', async () => {
  const tauri = quickTauri();
  await render(QuickAskComponent, { providers: [{ provide: TauriService, useValue: tauri }] });
  const field = (await screen.findByRole('textbox', {
    name: 'Zapytaj lLLM',
  })) as HTMLTextAreaElement;
  await waitFor(() => expect(document.activeElement).toBe(field));
  expect(await screen.findByText('qwen3-coder-30b')).toBeTruthy();
  key(field, 'Enter');
  expect(tauri.quickAsk, 'an empty field sends nothing').not.toHaveBeenCalled();
  field.value = 'Ile to 2+2?';
  field.dispatchEvent(new Event('input'));
  key(field, 'Enter', { shiftKey: true });
  expect(tauri.quickAsk, 'Shift+Enter = new line').not.toHaveBeenCalled();
  key(field, 'Enter');
  expect(tauri.quickAsk).toHaveBeenCalledWith('Ile to 2+2?');
  await waitFor(() => expect(field.value).toBe(''));
});

test('przycisk wysyłania działa jak Enter; Esc chowa okno', async () => {
  const tauri = quickTauri();
  await render(QuickAskComponent, { providers: [{ provide: TauriService, useValue: tauri }] });
  const field = (await screen.findByRole('textbox', {
    name: 'Zapytaj lLLM',
  })) as HTMLTextAreaElement;
  field.value = 'Pytanie';
  field.dispatchEvent(new Event('input'));
  screen.getByRole('button', { name: 'Wyślij do nowej rozmowy (Enter)' }).click();
  expect(tauri.quickAsk).toHaveBeenCalledWith('Pytanie');
  key(field, 'Escape');
  expect(tauri.hideQuickAsk).toHaveBeenCalled();
});
