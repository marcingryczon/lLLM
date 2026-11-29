import { expect, test, vi } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { ToolCallCardComponent } from './tool-call-card.component';

test('wykonane narzędzie: nazwa, argumenty, czas i wynik', async () => {
  await render(ToolCallCardComponent, {
    inputs: { name: 'read_file', args: '{"path":"D:\\\\a.sql"}', status: 'done', output: 'SELECT 1;', durationMs: 38 },
  });
  expect(screen.getByText('read_file')).toBeTruthy();
  expect(screen.getByText(/"path"/)).toBeTruthy();
  expect(screen.getByText(/wykonano · 38 ms/i)).toBeTruthy();
  expect(screen.getByText('SELECT 1;')).toBeTruthy();
});

test('błąd i narzędzie w toku mają własne statusy', async () => {
  const { rerender } = await render(ToolCallCardComponent, {
    inputs: { name: 'read_file', args: '{}', status: 'error', output: 'Plik nie istnieje', durationMs: null },
  });
  expect(screen.getByText(/^błąd$/i)).toBeTruthy();
  expect(screen.getByText('Plik nie istnieje')).toBeTruthy();
  await rerender({ inputs: { name: 'read_file', args: '{}', status: 'running', output: null, durationMs: null } });
  expect(screen.getByText(/w toku/i)).toBeTruthy();
});

test('długi wynik jest skrócony i da się go rozwinąć', async () => {
  const long = Array.from({ length: 20 }, (_, i) => `linia ${i + 1}`).join('\n');
  await render(ToolCallCardComponent, {
    inputs: { name: 'list_directory', args: '{}', status: 'done', output: long, durationMs: 5 },
  });
  expect(screen.queryByText(/linia 20/)).toBeNull();
  (await screen.findByRole('button', { name: /pokaż pełny wynik/i })).click();
  expect(await screen.findByText(/linia 20/)).toBeTruthy();
});

test('wywołanie czekające na zgodę pokazuje powód i wysyła decyzję', async () => {
  const decide = vi.fn();
  await render(ToolCallCardComponent, {
    inputs: {
      name: 'read_file', args: '{"path":"C:\\\\Windows\\\\win.ini"}', status: 'pending',
      reason: 'Ścieżka spoza dozwolonych katalogów: C:\\Windows\\win.ini',
    },
    on: { decide },
  });
  expect(screen.getByText(/czeka na zgodę/i)).toBeTruthy();
  expect(screen.getByText(/spoza dozwolonych katalogów/i)).toBeTruthy();

  screen.getByRole('button', { name: /^zezwól$/i }).click();
  screen.getByRole('button', { name: /odrzuć/i }).click();
  screen.getByRole('checkbox', { name: /zawsze zezwalaj na read_file w tej sesji/i }).click();
  screen.getByRole('button', { name: /^zezwól$/i }).click();
  expect(decide.mock.calls.map(c => c[0])).toEqual(['allow', 'deny', 'allowSession']);
});

