import { afterEach, expect, test, vi } from 'vitest';
import { copyText } from './clipboard';

const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
afterEach(() => {
  if (original) Object.defineProperty(navigator, 'clipboard', original);
  else delete (navigator as { clipboard?: unknown }).clipboard;
  vi.restoreAllMocks();
});

test('copyText używa Clipboard API, gdy jest dostępne', async () => {
  const writeText = vi.fn((_: string) => Promise.resolve());
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
  expect(await copyText('abc')).toBe(true);
  expect(writeText).toHaveBeenCalledWith('abc');
});

test('copyText bez Clipboard API kopiuje przez execCommand i sprząta po sobie', async () => {
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined });
  const exec = vi.fn((_: string) => true);
  Object.defineProperty(document, 'execCommand', { configurable: true, value: exec });
  expect(await copyText('xyz')).toBe(true);
  delete (document as { execCommand?: unknown }).execCommand;
  expect(exec).toHaveBeenCalledWith('copy');
  expect(document.querySelector('textarea')).toBeNull();
});
