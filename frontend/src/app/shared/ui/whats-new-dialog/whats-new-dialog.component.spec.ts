import { expect, test } from 'vitest';
import { page } from 'vitest/browser';
import { render, screen } from '@testing-library/angular';
import { WhatsNewDialogComponent } from './whats-new-dialog.component';

const longNotes = Array.from(
  { length: 12 },
  (_, i) => `<h3>0.${12 - i}.0</h3><ul><li>Zmiana A</li><li>Zmiana B</li><li>Zmiana C</li></ul>`,
).join('');

test('długa historia: przewija się tylko treść, tytuł i „OK” są zawsze widoczne', async () => {
  await page.viewport(900, 420);
  await render(WhatsNewDialogComponent, {
    inputs: { heading: 'Co nowego w lLLM', wide: true, notesHtml: longNotes },
  });
  const dialog = screen.getByRole('dialog');
  const notes = dialog.querySelector('.notes') as HTMLElement;
  expect(notes.scrollHeight).toBeGreaterThan(notes.clientHeight);
  notes.scrollTop = notes.scrollHeight;
  const title = screen.getByRole('heading', { name: 'Co nowego w lLLM' }).getBoundingClientRect();
  const ok = screen.getByRole('button', { name: 'OK' }).getBoundingClientRect();
  expect(title.top).toBeGreaterThanOrEqual(0);
  expect(ok.bottom).toBeLessThanOrEqual(window.innerHeight);
  expect(dialog.scrollTop).toBe(0);
  // version headings from the rendered Markdown get the section style (border between versions)
  const second = notes.querySelectorAll('h3')[1];
  expect(getComputedStyle(second).borderTopStyle).toBe('solid');
});

test('fokus: „OK” po otwarciu, Tab zostaje w oknie', async () => {
  await render(WhatsNewDialogComponent, {
    inputs: { version: '0.9.0', notesHtml: '<p>Zmiany</p>' },
  });
  const ok = screen.getByRole('button', { name: 'OK' });
  await new Promise((r) => setTimeout(r));
  expect(document.activeElement).toBe(ok);
  ok.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
  expect(document.activeElement, 'the only button: Tab stays on it').toBe(ok);
});
