import { expect, test, vi } from 'vitest';
import { render, screen, waitFor, within } from '@testing-library/angular';
import { StatsComponent } from './stats.component';
import { TauriService } from '../../core/tauri.service';
import type { UsageStats } from '../../core/types';

const days = (n: number) =>
  Array.from({ length: n }, (_, i) => {
    const d = new Date(2026, 10, 7 + i);
    const iso = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    return { day: iso, replies: i === n - 4 ? 18 : i % 5, tokens: 1000 * i };
  });

const STATS: UsageStats = {
  sessions: 48,
  messages: 312,
  replies: 156,
  promptTokens: 2_400_000,
  completionTokens: 186_400,
  tokensPerS: 38.24,
  firstTokenMs: 900,
  models: [
    {
      model: 'Qwen4-35B-A3B',
      replies: 98,
      promptTokens: 1_900_000,
      completionTokens: 142_000,
      tokensPerS: 41.6,
      firstTokenMs: 1200,
    },
    {
      model: '',
      replies: 3,
      promptTokens: 0,
      completionTokens: 0,
      tokensPerS: null,
      firstTokenMs: null,
    },
  ],
  days: days(30),
};

function mockTauri(stats: UsageStats = STATS) {
  const tauri = new TauriService();
  tauri.usageStats = vi.fn(async () => stats);
  return tauri;
}

test('statystyki 30 dni: kafelki, wykres odpowiedzi dziennie i tabela modeli', async () => {
  const tauri = mockTauri();
  await render(StatsComponent, { providers: [{ provide: TauriService, useValue: tauri }] });
  await screen.findByText('312 wiadomości');
  expect(tauri.usageStats).toHaveBeenCalledWith(30);
  const tiles = screen.getAllByRole('group').map((t) => t.textContent?.replace(/\s+/g, ' ').trim());
  expect(tiles).toEqual([
    'Rozmowy 48 312 wiadomości',
    'Odpowiedzi 156 śr. 1. token 0,9 s',
    'Tokeny wejścia 2,4 mln śr. 15,4 tys. na odpowiedź',
    'Tokeny wyjścia 186 tys. śr. 38,2 tok/s',
  ]);
  const chart = screen.getByRole('img', { name: /odpowiedzi dziennie/i });
  expect(chart.querySelectorAll('.bar')).toHaveLength(30);
  expect(screen.getByText(/najwięcej: 18/)).toBeTruthy();

  const rows = within(screen.getByRole('table', { name: 'Modele' }))
    .getAllByRole('row')
    .map((r) =>
      Array.from(r.querySelectorAll('th,td')).map((c) =>
        c.textContent?.replace(/\s+/g, ' ').trim(),
      ),
    );
  expect(rows[1]).toEqual(['Qwen4-35B-A3B', '98', '1,9 mln / 142 tys.', '41,6', '1,2 s']);
  expect(rows[2]).toEqual(['(nieznany model)', '3', '0 / 0', '—', '—']);
});

test('najechanie na słupek pokazuje dzień, odpowiedzi i tokeny; tabela dni dla czytników ekranu', async () => {
  await render(StatsComponent, { providers: [{ provide: TauriService, useValue: mockTauri() }] });
  const chart = await screen.findByRole('img', { name: /odpowiedzi dziennie/i });
  const bar = chart.querySelectorAll<HTMLElement>('.bar-slot')[26];
  bar.dispatchEvent(new MouseEvent('mouseenter'));
  const tip = await screen.findByRole('tooltip');
  expect(tip.textContent?.replace(/\s+/g, ' ')).toContain('czwartek, 3 grudnia');
  expect(tip.textContent).toContain('18 odpowiedzi');
  expect(chart.getAttribute('aria-describedby')).toBeTruthy();
  expect(
    document.getElementById(chart.getAttribute('aria-describedby')!)?.querySelectorAll('tr').length,
  ).toBeGreaterThan(30);
});

test('zakres 7 dni / wszystko ładuje statystyki na nowo; pusty okres ma opis zamiast wykresu', async () => {
  const empty = {
    ...STATS,
    sessions: 0,
    messages: 0,
    replies: 0,
    promptTokens: 0,
    completionTokens: 0,
    tokensPerS: null,
    firstTokenMs: null,
    models: [],
    days: days(7).map((d) => ({ ...d, replies: 0, tokens: 0 })),
  };
  const tauri = mockTauri();
  await render(StatsComponent, { providers: [{ provide: TauriService, useValue: tauri }] });
  await screen.findByText('312 wiadomości');
  tauri.usageStats = vi.fn(async () => empty);
  screen.getByRole('radio', { name: '7 dni' }).click();
  await waitFor(() => expect(tauri.usageStats).toHaveBeenCalledWith(7));
  expect(await screen.findByText(/brak odpowiedzi w tym okresie/i)).toBeTruthy();
  expect(screen.getByRole('radio', { name: '7 dni' }).getAttribute('aria-checked')).toBe('true');
  screen.getByRole('radio', { name: 'Wszystko' }).click();
  await waitFor(() => expect(tauri.usageStats).toHaveBeenCalledWith(null));
});
