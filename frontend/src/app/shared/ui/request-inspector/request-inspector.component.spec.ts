import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { RequestInspectorComponent, kindLabel, tokensLabel } from './request-inspector.component';
import type { RequestEntry } from '../../../core/types';

function entry(over: Partial<RequestEntry>): RequestEntry {
  return {
    id: 1,
    sessionId: 's1',
    kind: 'chat',
    step: null,
    atMs: new Date(2026, 11, 6, 6, 16, 21).getTime(),
    url: 'http://localhost:5000/v1/chat/completions',
    request: '{\n  "model": "qwen",\n  "messages": []\n}',
    status: 200,
    state: 'completed',
    error: null,
    stats: {
      promptTokens: 14811,
      completionTokens: 153,
      firstTokenMs: 24700,
      genMs: 1690,
      hitLimit: false,
    },
    finishReason: 'tool_calls',
    response: 'web_search({"query":"three.js"})',
    done: true,
    ...over,
  };
}

test('etykiety: rodzaj zapytania i tokeny', () => {
  expect(kindLabel(entry({ kind: 'agent', step: 3 }))).toBe('agent · krok 3');
  expect(kindLabel(entry({ kind: 'summary' }))).toBe('streszczenie');
  expect(kindLabel(entry({ kind: 'title' }))).toBe('tytuł');
  expect(kindLabel(entry({ kind: 'chat' }))).toBe('czat');
  expect(tokensLabel(entry({}))).toBe('14 811 → 153 tok');
  expect(tokensLabel(entry({ done: false, state: 'running', stats: null }))).toBe(
    'czeka na odpowiedź…',
  );
  // Stopped before the server answered: no counts, no status — and not "waiting".
  expect(tokensLabel(entry({ state: 'cancelled', status: null, stats: null }))).toBe('zatrzymane');
  expect(tokensLabel(entry({ error: 'api error 401', stats: null }))).toBe('błąd');
});

test('zapytanie zatrzymane przed odpowiedzią serwera: stan „zatrzymane”, bez statusu HTTP', async () => {
  await render(RequestInspectorComponent, {
    inputs: {
      entries: [
        entry({ state: 'cancelled', status: null, stats: null, response: '', finishReason: null }),
      ],
    },
  });
  const dialog = screen.getByRole('dialog', { name: 'Inspektor zapytań' });
  expect(dialog.textContent).toContain('zatrzymane');
  expect(dialog.textContent).not.toContain('200');
});

test('lista zapytań sesji, szczegóły wybranego, zakładki Zapytanie / Odpowiedź i Kopiuj', async () => {
  const closed = vi.fn();
  const copy = vi.fn();
  await render(RequestInspectorComponent, {
    inputs: {
      entries: [
        entry({ id: 3, kind: 'agent', step: 2 }),
        entry({
          id: 2,
          kind: 'summary',
          request: '{ "summary": true }',
          response: 'Streszczenie rozmowy',
          finishReason: 'stop',
        }),
      ],
    },
    on: { closed, copy },
  });
  const dialog = screen.getByRole('dialog', { name: 'Inspektor zapytań' });
  const items = screen.getAllByRole('option');
  expect(items.map((i) => i.getAttribute('aria-label'))).toEqual([
    'agent · krok 2, 06:16:21, 14 811 → 153 tok',
    'streszczenie, 06:16:21, 14 811 → 153 tok',
  ]);
  expect(items[0].getAttribute('aria-selected')).toBe('true');
  expect(dialog.textContent).toContain('POST /v1/chat/completions');
  expect(dialog.textContent).toContain('200');
  expect(dialog.textContent).toContain('1. token 24,7 s');
  expect(dialog.textContent).toContain('90,5 tok/s');
  expect(screen.getByTestId('inspector-body').textContent).toContain('"model": "qwen"');

  items[1].click();
  await waitFor(() =>
    expect(screen.getByTestId('inspector-body').textContent).toContain('"summary": true'),
  );
  screen.getByRole('tab', { name: 'Odpowiedź' }).click();
  await waitFor(() =>
    expect(screen.getByTestId('inspector-body').textContent).toBe('Streszczenie rozmowy'),
  );
  screen.getByRole('button', { name: 'Kopiuj' }).click();
  expect(copy).toHaveBeenCalledWith('Streszczenie rozmowy');
  screen.getByRole('button', { name: 'Zamknij' }).click();
  expect(closed).toHaveBeenCalled();
});

test('błąd serwera i zapytanie bez odpowiedzi; pusta lista', async () => {
  const { rerender } = await render(RequestInspectorComponent, {
    inputs: {
      entries: [
        entry({
          status: 401,
          error: 'api error 401: brak klucza',
          stats: null,
          response: null,
          finishReason: null,
        }),
      ],
    },
  });
  expect(screen.getByRole('dialog').textContent).toContain('api error 401: brak klucza');
  await rerender({ inputs: { entries: [] } });
  expect(screen.getByRole('dialog').textContent).toContain('Brak zapytań w tej sesji');
});

test('fokus: na wybranym zapytaniu po otwarciu, Tab i Shift+Tab nie wychodzą z okna', async () => {
  await render(RequestInspectorComponent, {
    inputs: { entries: [entry({ id: 2 }), entry({ id: 1 })] },
  });
  const rows = screen.getAllByRole('option');
  await waitFor(() => expect(document.activeElement).toBe(rows[0]));
  const close = screen.getByRole('button', { name: 'Zamknij' });
  close.focus();
  close.dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true, cancelable: true }),
  );
  const dialog = screen.getByRole('dialog');
  expect(
    dialog.contains(document.activeElement),
    'Shift+Tab from the first wraps to the last',
  ).toBe(true);
  expect(document.activeElement).not.toBe(close);
});
