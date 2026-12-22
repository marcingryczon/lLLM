import { expect, test, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/angular';
import { ModeMenuComponent } from './mode-menu.component';

const EFFORTS = [
  { value: '', label: 'auto' },
  { value: 'high', label: 'high' },
];
const ASSISTANTS = [
  { id: 'tr', name: 'Tłumacz', line: 'model rozmowy · bez agenta' },
  { id: 'rev', name: 'Recenzent kodu', line: 'Qwen3 · agent' },
];

test('jeden przycisk streszcza ustawienia rozmowy, a menu zmienia je bez zamykania', async () => {
  const on = {
    modePicked: vi.fn(),
    webToggled: vi.fn(),
    computerToggled: vi.fn(),
    effortPicked: vi.fn(),
  };
  const { fixture } = await render(ModeMenuComponent, {
    inputs: { mode: 'agent', web: true, efforts: EFFORTS, effort: 'high' },
    on,
  });
  const chip = screen.getByRole('button', {
    name: 'Tryb rozmowy: Agent, Internet, myślenie: high',
  });
  expect(chip.textContent).toMatch(/Agent\s*high/);
  chip.click();
  const panel = within(await screen.findByRole('dialog', { name: 'Tryb rozmowy' }));
  const modes = within(panel.getByRole('radiogroup', { name: 'Tryb' })).getAllByRole('radio');
  expect(modes.map((m) => m.querySelector('.pop-label')?.textContent)).toEqual([
    'Czat',
    'Agent',
    'Tylko odczyt',
    'Autonomiczny',
  ]);
  expect(modes[1].getAttribute('aria-checked')).toBe('true');
  modes[1].click();
  expect(on.modePicked, 'already chosen').not.toHaveBeenCalled();
  modes[2].click();
  expect(on.modePicked).toHaveBeenCalledExactlyOnceWith('read-only');
  panel.getByRole('switch', { name: 'Internet' }).click();
  expect(on.webToggled).toHaveBeenCalledOnce();
  panel.getByRole('switch', { name: 'Sterowanie komputerem' }).click();
  expect(on.computerToggled).toHaveBeenCalledOnce();
  panel.getByRole('radio', { name: 'auto' }).click();
  expect(on.effortPicked).toHaveBeenCalledExactlyOnceWith('');
  expect(screen.getByRole('dialog'), 'several things can be set at once').toBeTruthy();
  expect(panel.queryByRole('button', { name: /asystent/i }), 'none saved').toBeNull();

  fixture.componentRef.setInput('mode', 'chat');
  const computer = panel.getByRole('switch', { name: 'Sterowanie komputerem' });
  await waitFor(() => expect(computer.getAttribute('aria-disabled')).toBe('true'));
  computer.click();
  expect(on.computerToggled, 'needs the agent').toHaveBeenCalledOnce();
});

test('„Mniej narzędzi”: przełącznik działa z agentem i jest w opisie przycisku', async () => {
  const leanToggled = vi.fn();
  const { fixture } = await render(ModeMenuComponent, {
    inputs: { mode: 'agent', lean: true, efforts: EFFORTS, effort: '' },
    on: { leanToggled },
  });
  const chip = screen.getByRole('button', { name: 'Tryb rozmowy: Agent, mniej narzędzi' });
  chip.click();
  const panel = within(await screen.findByRole('dialog', { name: 'Tryb rozmowy' }));
  const lean = panel.getByRole('switch', { name: 'Mniej narzędzi' });
  expect(lean.getAttribute('aria-checked')).toBe('true');
  lean.click();
  expect(leanToggled).toHaveBeenCalledOnce();
  fixture.componentRef.setInput('mode', 'chat');
  await waitFor(() => expect(lean.getAttribute('aria-disabled')).toBe('true'));
  expect(lean.getAttribute('aria-checked'), 'no tools in a plain chat').toBe('false');
  lean.click();
  expect(leanToggled, 'needs the agent').toHaveBeenCalledOnce();
});

test('tryb autonomiczny jest oznaczony jako ryzykowny; wybór zamyka menu, bo pyta o potwierdzenie', async () => {
  const modePicked = vi.fn();
  const { fixture } = await render(ModeMenuComponent, {
    inputs: { mode: 'agent', efforts: EFFORTS },
    on: { modePicked },
  });
  const chip = screen.getByRole('button', { name: /tryb rozmowy/i });
  expect(chip.classList).not.toContain('risky');
  chip.click();
  const auto = await screen.findByRole('radio', { name: /autonomiczny/i });
  expect(auto.textContent).toMatch(/bez pytania/i);
  auto.click();
  expect(modePicked).toHaveBeenCalledWith('autonomous');
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(document.activeElement).toBe(chip);
  fixture.componentRef.setInput('mode', 'autonomous');
  await waitFor(() => expect(chip.classList).toContain('risky'));
});

test('asystenci rozwijają się w menu; strzałki chodzą po pozycjach, Esc zamyka', async () => {
  const assistantPicked = vi.fn();
  const manageAssistants = vi.fn();
  await render(ModeMenuComponent, {
    inputs: { mode: 'chat', efforts: EFFORTS, assistants: ASSISTANTS, assistantId: 'tr' },
    on: { assistantPicked, manageAssistants },
  });
  const chip = screen.getByRole('button', { name: /asystent: tłumacz/i });
  expect(chip.textContent).toContain('Tłumacz');
  chip.click();
  const row = await screen.findByRole('button', { name: /^asystent/i, expanded: false });
  row.click();
  const list = within(await screen.findByRole('radiogroup', { name: 'Asystent' }));
  const items = list.getAllByRole('radio');
  expect(items.map((i) => i.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
    'Bez asystenta prompt z ustawień',
    'Tłumacz model rozmowy · bez agenta',
    'Recenzent kodu Qwen3 · agent',
  ]);
  items[2].focus();
  items[2].dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
  expect(document.activeElement).toBe(items[1]);
  items[2].click();
  items[0].click();
  expect(assistantPicked.mock.calls).toEqual([['rev'], [null]]);
  items[1].dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  expect(document.activeElement).toBe(chip);
  chip.click();
  (await screen.findByRole('button', { name: /^asystent/i, expanded: false })).click();
  (await screen.findByRole('button', { name: 'Zarządzaj asystentami…' })).click();
  expect(manageAssistants).toHaveBeenCalledOnce();
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
});

test('poziom myślenia ustawiony przez asystenta widać, ale nie zmienia się go w menu', async () => {
  const picked: string[] = [];
  await render(ModeMenuComponent, {
    inputs: {
      mode: 'agent' as const,
      efforts: [
        { value: '', label: 'auto' },
        { value: 'high', label: 'high' },
      ],
      effort: 'high',
      effortLockedBy: 'Recenzent',
    },
    on: { effortPicked: (v: string) => picked.push(v) },
  });
  screen.getByRole('button', { name: /tryb rozmowy/i }).click();
  const high = await screen.findByRole('radio', { name: 'high' });
  expect(high.getAttribute('aria-checked')).toBe('true');
  screen.getByRole('radio', { name: 'auto' }).click();
  expect(picked).toEqual([]);
  expect(screen.getByText(/Recenzent/)).toBeTruthy();
});

test('bazy wiedzy: widać włączone, przełącznik działa dla jednej rozmowy', async () => {
  const knowledgeToggled = vi.fn();
  const knowledge = [
    { id: 'a', name: 'Kadry', line: '3 pliki' },
    { id: 'b', name: 'Umowy', line: '1 plik' },
  ];
  const view = await render(ModeMenuComponent, {
    inputs: { mode: 'chat', efforts: [], knowledge, knowledgeOn: ['b'] },
    on: { knowledgeToggled },
  });
  const chip = screen.getByRole('button', { name: /wiedza: umowy/i });
  chip.click();
  view.detectChanges();
  screen.getByRole('button', { name: /wiedza.*umowy/i, expanded: false }).click();
  view.detectChanges();
  expect(screen.getByRole('switch', { name: 'Umowy' }).getAttribute('aria-checked')).toBe('true');
  screen.getByRole('switch', { name: 'Kadry' }).click();
  expect(knowledgeToggled).toHaveBeenCalledWith('a');
});

const PROFILES = [
  { id: 'pc', name: 'Tabby · PC', line: 'qwen · pc:5000' },
  { id: 'lap', name: 'Laptop', line: 'gemma · laptop:1234' },
];

test('połączenie rozmowy: widać jej profil, można wybrać inny albo aktywne połączenie', async () => {
  const profilePicked = vi.fn();
  await render(ModeMenuComponent, {
    inputs: { profiles: PROFILES, profileId: 'lap' },
    on: { profilePicked },
  });
  screen.getByRole('button', { name: /tryb rozmowy/i }).click();
  const row = await screen.findByRole('button', { name: /połączenie\s*laptop/i, expanded: false });
  row.click();
  const group = await screen.findByRole('radiogroup', { name: 'Połączenie' });
  const choices = within(group).getAllByRole('radio');
  expect(choices.map((c) => c.querySelector('.pop-label')?.textContent)).toEqual([
    'Aktywne połączenie',
    'Tabby · PC',
    'Laptop',
  ]);
  expect(choices[2].getAttribute('aria-checked')).toBe('true');
  choices[1].click();
  expect(profilePicked).toHaveBeenCalledWith('pc');
  choices[0].click();
  expect(profilePicked).toHaveBeenCalledWith(null);
});

test('profil rozmowy usunięty: menu mówi, że trzeba wybrać inny', async () => {
  await render(ModeMenuComponent, { inputs: { profiles: PROFILES, profileId: 'usuniety' } });
  const chip = screen.getByRole('button', { name: /tryb rozmowy/i });
  expect(chip.getAttribute('aria-label')).toMatch(/profil połączenia usunięty/);
  chip.click();
  expect(await screen.findByText(/Profil tej rozmowy usunięto/)).toBeTruthy();
  const row = screen.getByRole('button', { name: /połączenie/i, expanded: true });
  expect(row, 'opened by itself, so the choice is in view').toBeTruthy();
});

test('bez zapisanych profili (albo przed pierwszym pytaniem) nie ma sekcji połączenia', async () => {
  await render(ModeMenuComponent, { inputs: { profiles: [], profileId: null } });
  screen.getByRole('button', { name: /tryb rozmowy/i }).click();
  await screen.findByRole('dialog', { name: 'Tryb rozmowy' });
  expect(screen.queryByRole('button', { name: /połączenie/i })).toBeNull();
});

const MCP = [
  { id: 'a', name: 'lmock', on: true },
  { id: 'b', name: 'blender', on: false },
];

test('serwery MCP: sekcja pokazuje, ile jest włączonych, a przełącznik zmienia jeden serwer', async () => {
  const mcpToggled = vi.fn();
  await render(ModeMenuComponent, { inputs: { mode: 'agent', mcp: MCP }, on: { mcpToggled } });
  const chip = screen.getByRole('button', { name: /tryb rozmowy/i });
  expect(chip.getAttribute('aria-label')).toMatch(/MCP: 1 z 2/);
  chip.click();
  const row = await screen.findByRole('button', { name: /serwery mcp/i });
  expect(row.textContent).toMatch(/1 z 2/);
  row.click();
  const group = await screen.findByRole('group', { name: 'Serwery MCP' });
  const blender = within(group).getByRole('switch', { name: 'blender' });
  expect(blender.getAttribute('aria-checked')).toBe('false');
  expect(within(group).getByRole('switch', { name: 'lmock' }).getAttribute('aria-checked')).toBe(
    'true',
  );
  blender.click();
  expect(mcpToggled).toHaveBeenCalledExactlyOnceWith('b');
});

test.each([
  ['czat', { mode: 'chat' as const, mcp: MCP }],
  ['„Mniej narzędzi”', { mode: 'agent' as const, mcp: MCP, lean: true }],
  ['brak zapisanych serwerów', { mode: 'agent' as const, mcp: [] }],
])('serwerów MCP nie ma w menu: %s', async (_name, inputs) => {
  await render(ModeMenuComponent, { inputs });
  screen.getByRole('button', { name: /tryb rozmowy/i }).click();
  await screen.findByRole('dialog', { name: 'Tryb rozmowy' });
  expect(screen.queryByRole('button', { name: /serwery mcp/i })).toBeNull();
});
