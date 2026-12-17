import { render, screen } from '@testing-library/angular';
import { expect, test, vi } from 'vitest';
import { DictateButtonComponent } from './dictate-button.component';

async function setup(transcribe: (audio: string) => Promise<string>, start?: () => Promise<never>) {
  const recording = { stop: vi.fn(async () => 'V0FW'), cancel: vi.fn() };
  const text = vi.fn();
  const failed = vi.fn();
  const view = await render(DictateButtonComponent, {
    inputs: { transcribe, start: start ?? (async () => recording) },
    on: { text, failed },
  });
  return { view, recording, text, failed };
}

test('kliknięcie nagrywa, drugie zamienia nagranie na tekst', async () => {
  const transcribe = vi.fn(async () => 'Dodaj test.');
  const { text } = await setup(transcribe);
  screen.getByRole('button', { name: 'Dyktuj' }).click();
  (await screen.findByRole('button', { name: /zakończ/i })).click();
  expect(await screen.findByRole('button', { name: 'Dyktuj' })).toBeTruthy();
  await vi.waitFor(() => expect(text).toHaveBeenCalledExactlyOnceWith('Dodaj test.'));
  expect(transcribe).toHaveBeenCalledWith('V0FW');
});

test('Esc wyrzuca nagranie i nie zatrzymuje odpowiedzi', async () => {
  const transcribe = vi.fn(async () => 'x');
  const { recording } = await setup(transcribe);
  const chat = vi.fn();
  document.addEventListener('keydown', chat);
  screen.getByRole('button', { name: 'Dyktuj' }).click();
  await screen.findByRole('button', { name: /zakończ/i });
  document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  expect(await screen.findByRole('button', { name: 'Dyktuj' })).toBeTruthy();
  document.removeEventListener('keydown', chat);
  expect(recording.cancel).toHaveBeenCalledOnce();
  expect(transcribe).not.toHaveBeenCalled();
  expect(chat).not.toHaveBeenCalled();
});

test('brak zgody na mikrofon jest nazwany', async () => {
  const denied = await setup(
    async () => '',
    () => Promise.reject(new DOMException('', 'NotAllowedError')),
  );
  screen.getByRole('button', { name: 'Dyktuj' }).click();
  await vi.waitFor(() =>
    expect(denied.failed).toHaveBeenCalledWith(expect.stringMatching(/mikrofon/i)),
  );
});

test('nagranie bez mowy jest nazwane', async () => {
  const silent = await setup(async () => '');
  screen.getByRole('button', { name: 'Dyktuj' }).click();
  (await screen.findByRole('button', { name: /zakończ/i })).click();
  await vi.waitFor(() => expect(silent.failed).toHaveBeenCalledOnce());
});
