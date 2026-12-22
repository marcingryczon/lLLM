import { expect, test, vi } from 'vitest';
import { render, screen } from '@testing-library/angular';
import { ToolCallCardComponent } from './tool-call-card.component';

test('wykonane narzędzie: nazwa, argumenty, czas i wynik', async () => {
  await render(ToolCallCardComponent, {
    inputs: {
      name: 'read_file',
      args: '{"path":"D:\\\\a.sql"}',
      status: 'done',
      output: 'SELECT 1;',
      durationMs: 38,
    },
  });
  expect(screen.getByText('read_file')).toBeTruthy();
  expect(screen.getByText(/"path"/)).toBeTruthy();
  expect(screen.getByText(/wykonano · 38 ms/i)).toBeTruthy();
  expect(screen.getByText('SELECT 1;')).toBeTruthy();
});

test('błąd i narzędzie w toku mają własne statusy', async () => {
  const { rerender } = await render(ToolCallCardComponent, {
    inputs: {
      name: 'read_file',
      args: '{}',
      status: 'error',
      output: 'Plik nie istnieje',
      durationMs: null,
    },
  });
  expect(screen.getByText(/^błąd$/i)).toBeTruthy();
  expect(screen.getByText('Plik nie istnieje')).toBeTruthy();
  await rerender({
    inputs: { name: 'read_file', args: '{}', status: 'running', output: null, durationMs: null },
  });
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
      name: 'read_file',
      args: '{"path":"C:\\\\Windows\\\\win.ini"}',
      status: 'pending',
      reason: 'Ścieżka spoza dozwolonych katalogów: C:\\Windows\\win.ini',
    },
    on: { decide },
  });
  expect(screen.getByText(/czeka na zgodę/i)).toBeTruthy();
  expect(screen.getByText(/spoza dozwolonych katalogów/i)).toBeTruthy();

  screen.getByRole('button', { name: /^zezwól$/i }).click();
  screen.getByRole('button', { name: /odrzuć/i }).click();
  const scope = screen.getByRole('combobox', { name: /w tej sesji/i }) as HTMLSelectElement;
  expect([...scope.options].map((o) => o.text)).toEqual([
    'pytaj za każdym razem',
    'ten folder',
    'wszystkie read_file',
  ]);
  scope.value = 'narrow';
  scope.dispatchEvent(new Event('change'));
  screen.getByRole('button', { name: /^zezwól$/i }).click();
  scope.value = 'tool';
  scope.dispatchEvent(new Event('change'));
  screen.getByRole('button', { name: /^zezwól$/i }).click();
  expect(decide.mock.calls.map((c) => c[0])).toEqual([
    'allow',
    'deny',
    'allowSession',
    'allowSessionTool',
  ]);
});

test('zakres zgody w sesji: polecenie albo wszystkie polecenia; narzędzie MCP bez węższego zakresu', async () => {
  const { rerender } = await render(ToolCallCardComponent, {
    inputs: {
      name: 'run_command',
      args: '{"command":"npm test"}',
      status: 'pending',
      reason: 'Polecenie powłoki: npm test',
    },
  });
  const options = () =>
    [...(screen.getByRole('combobox', { name: /w tej sesji/i }) as HTMLSelectElement).options].map(
      (o) => o.text,
    );
  expect(options()).toEqual([
    'pytaj za każdym razem',
    'to polecenie',
    'wszystkie polecenia (run_command)',
  ]);
  await rerender({
    inputs: {
      name: 'start_process',
      args: '{"command":"npm run dev"}',
      status: 'pending',
      reason: 'Proces w tle: npm run dev',
    },
  });
  expect(options()).toEqual([
    'pytaj za każdym razem',
    'to polecenie',
    'wszystkie procesy w tle (start_process)',
  ]);
  await rerender({
    inputs: {
      name: 'git_commit',
      args: '{"path":"D:/Repo","message":"x"}',
      status: 'pending',
      reason: 'Commit',
    },
  });
  expect(options()).toEqual(['pytaj za każdym razem', 'to repozytorium', 'wszystkie git_commit']);
  await rerender({
    inputs: {
      name: 'mcp__github__create_issue',
      args: '{}',
      status: 'pending',
      reason: 'Narzędzie MCP',
    },
  });
  expect(options()).toEqual(['pytaj za każdym razem', 'wszystkie mcp__github__create_issue']);
});

test('zgoda na zmianę pliku pokazuje diff: usunięte i dodane linie są oznaczone', async () => {
  const diff = [
    '@@ -1,3 +1,3 @@',
    ' SELECT o.id',
    '-FROM orders o',
    '+FROM orders o USE INDEX (i)',
    ' LIMIT 100',
  ].join(String.fromCharCode(10));
  await render(ToolCallCardComponent, {
    inputs: {
      name: 'edit_file',
      args: '{}',
      status: 'pending',
      reason: 'Zmiana pliku: D:/a.sql',
      diff,
    },
  });
  const box = screen.getByRole('region', { name: 'Podgląd zmian' });
  expect(box.querySelector('.del')?.textContent).toBe('-FROM orders o');
  expect(box.querySelector('.add')?.textContent).toBe('+FROM orders o USE INDEX (i)');
  expect(box.querySelectorAll('.ctx').length).toBe(2);
  expect(box.querySelector('.hunk')?.textContent).toContain('@@');
});

test('„Zezwól zawsze” zapisuje regułę na stałe (decyzja allowAlways)', async () => {
  const decisions: string[] = [];
  await render(ToolCallCardComponent, {
    inputs: {
      name: 'run_command',
      args: '{"command":"cargo test"}',
      status: 'pending',
      reason: 'Polecenie powłoki: cargo test',
    },
    on: { decide: (d: string) => decisions.push(d) },
  });
  screen.getByRole('button', { name: 'Zezwól zawsze' }).click();
  expect(decisions).toEqual(['allowAlways']);
});

test('sterowanie komputerem: zgoda w sesji obejmuje jeden program, bez „Zezwól zawsze”', async () => {
  const decide = vi.fn();
  const { rerender } = await render(ToolCallCardComponent, {
    inputs: {
      name: 'click',
      args: '{"element":3,"_app":"notepad.exe","_title":"Notatnik"}',
      status: 'pending',
      reason: 'Kliknięcie w programie notepad.exe: element nr 3.',
    },
    on: { decide },
  });
  const scope = screen.getByRole('combobox', { name: /w tej sesji/i }) as HTMLSelectElement;
  expect([...scope.options].map((o) => o.text)).toEqual([
    'pytaj za każdym razem',
    'ten program (notepad.exe)',
  ]);
  expect(screen.queryByRole('button', { name: /zezwól zawsze/i })).toBeNull();
  scope.value = 'narrow';
  scope.dispatchEvent(new Event('change'));
  screen.getByRole('button', { name: /^zezwól$/i }).click();
  expect(decide).toHaveBeenCalledWith('allowSession');

  // the whole screen (no window chosen): nothing to grant for the session
  await rerender({
    inputs: { name: 'screenshot', args: '{}', status: 'pending', reason: 'Zrzut całego ekranu.' },
  });
  expect(screen.queryByRole('combobox', { name: /w tej sesji/i })).toBeNull();
  expect(screen.getByRole('button', { name: /^zezwól$/i })).toBeTruthy();
});

const mcpCall = { name: 'mcp__lmock__get_catalog', args: '{"kind":"widgets"}' };

test('wywołanie MCP to jedna linijka; argumenty i wynik są po rozwinięciu', async () => {
  await render(ToolCallCardComponent, {
    inputs: { ...mcpCall, status: 'done', output: 'katalog widżetów', durationMs: 12 },
  });
  const row = screen.getByRole('button', { name: /MCP.*lmock.*get_catalog/ });
  expect(row).toHaveAttribute('aria-expanded', 'false');
  expect(row.textContent).toMatch(/wykonano · 12 ms/i);
  expect(screen.queryByText('katalog widżetów')).toBeNull();
  expect(screen.queryByText(/"kind"/)).toBeNull();
  row.click();
  expect(await screen.findByText('katalog widżetów')).toBeTruthy();
  expect(screen.getByText(/"kind"/)).toBeTruthy();
  expect(row).toHaveAttribute('aria-expanded', 'true');
});

test('błąd narzędzia MCP widać bez rozwijania', async () => {
  await render(ToolCallCardComponent, {
    inputs: { ...mcpCall, status: 'error', output: 'brak projektu' },
  });
  expect(screen.getByText('brak projektu')).toBeTruthy();
});

test('prośba o zgodę na narzędzie MCP jest rozwinięta od razu, z argumentami', async () => {
  await render(ToolCallCardComponent, {
    inputs: { ...mcpCall, status: 'pending', reason: 'Narzędzie z serwera lmock' },
  });
  expect(screen.getByText('Narzędzie z serwera lmock')).toBeTruthy();
  expect(screen.getByText(/"kind"/)).toBeTruthy();
  expect(screen.getByRole('button', { name: /zezwól$/i })).toBeTruthy();
});
