import { expect, test, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/angular';
import { TestBed } from '@angular/core/testing';
import { DomSanitizer } from '@angular/platform-browser';
import { CompareDialogComponent } from './compare-dialog.component';
import type { ReplyVersion } from '../../../core/types';

const version = (
  index: number,
  model: string,
  content: string,
  current = false,
  extra: Partial<ReplyVersion> = {},
): ReplyVersion => ({
  index,
  current,
  model,
  content,
  toolSteps: 0,
  stats: null,
  cancelled: false,
  ...extra,
});

const columns = [
  {
    version: version(1, 'Qwen4-35B', 'Odpowiedź A', false, {
      stats: {
        promptTokens: 900,
        completionTokens: 312,
        firstTokenMs: 400,
        genMs: 6000,
        hitLimit: false,
      },
    }),
    html: '<p>Odpowiedź <strong>A</strong></p>',
  },
  {
    version: version(2, 'Gemma4-27B', 'Odpowiedź B', true, { toolSteps: 2 }),
    html: '<p>Odpowiedź B</p>',
  },
];

test('a column per version: model, stats, answer; the shown one is marked and cannot be picked again', async () => {
  await render(CompareDialogComponent, { inputs: { question: 'Jak wczytać plik?', columns } });
  const dialog = screen.getByRole('dialog', { name: 'Porównanie odpowiedzi' });
  expect(dialog.getAttribute('aria-modal')).toBe('true');
  expect(dialog.textContent).toContain('Na pytanie: „Jak wczytać plik?”');
  const cols = screen.getAllByRole('region');
  expect(cols.map((c) => c.getAttribute('aria-label'))).toEqual([
    'Wersja 1: Qwen4-35B',
    'Wersja 2: Gemma4-27B',
  ]);
  expect(cols[0].textContent).toContain('312 tokenów');
  expect(cols[0].querySelector('.body strong')?.textContent).toBe('A');
  expect(cols[1].textContent).toContain('Na ekranie');
  expect(cols[1].textContent).toContain('2 kroki narzędzi');
  const picks = screen.getAllByRole('button', { name: /Wybierz|Wybrana/ });
  expect(picks.map((b) => b.textContent?.trim())).toEqual(['Wybierz tę', 'Wybrana']);
  expect((picks[1] as HTMLButtonElement).disabled).toBe(true);
});

test('picking emits the version number; Esc and ✕ close; focus starts on the first pick and stays inside', async () => {
  const pick = vi.fn();
  const closed = vi.fn();
  await render(CompareDialogComponent, {
    inputs: { question: 'q', columns },
    on: { pick, closed },
  });
  const first = screen.getByRole('button', { name: 'Wybierz tę' });
  await waitFor(() => expect(document.activeElement).toBe(first));
  first.click();
  expect(pick).toHaveBeenCalledWith(1);
  const dialog = screen.getByRole('dialog');
  const tab = new KeyboardEvent('keydown', {
    key: 'Tab',
    bubbles: true,
    cancelable: true,
    shiftKey: true,
  });
  first.dispatchEvent(tab);
  expect(tab.defaultPrevented).toBe(true);
  expect(dialog.contains(document.activeElement)).toBe(true);
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
  expect(closed).toHaveBeenCalledTimes(1);
  screen.getByRole('button', { name: 'Zamknij' }).click();
  expect(closed).toHaveBeenCalledTimes(2);
});

test('code in an answer can be copied from the comparison', async () => {
  const writeText = vi.fn((_: string) => Promise.resolve());
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
  const html =
    '<div class="code-block"><div class="code-head"><button type="button" class="code-copy" aria-label="Kopiuj kod"></button></div><pre><code>let a = 1;</code></pre></div>';
  const { fixture } = await render(CompareDialogComponent, {
    inputs: { question: 'q', columns: [] },
  });
  // the chat passes trusted HTML from MarkdownService (with the copy button)
  const trusted = TestBed.inject(DomSanitizer).bypassSecurityTrustHtml(html);
  fixture.componentRef.setInput('columns', [
    { version: version(1, 'a', 'x'), html: trusted },
    { version: version(2, 'b', 'y', true), html: '' },
  ]);
  (await screen.findByRole('button', { name: 'Kopiuj kod' })).click();
  expect(writeText).toHaveBeenCalledWith('let a = 1;');
});

test('a version without a model or with a stopped answer says so', async () => {
  await render(CompareDialogComponent, {
    inputs: {
      question: 'q',
      columns: [
        { version: version(1, '', '', false, { model: null, cancelled: true }), html: '' },
        { version: version(2, 'm', 'x', true), html: '<p>x</p>' },
      ],
    },
  });
  const first = screen.getAllByRole('region')[0];
  expect(first.getAttribute('aria-label')).toBe('Wersja 1: model nieznany');
  expect(first.textContent).toContain('przerwana');
});
