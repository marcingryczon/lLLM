import { expect, test } from 'vitest';
import { forgetDraft, readDraft, writeDraft } from './drafts';

test('szkice są osobne dla rozmów i przeżywają ponowne uruchomienie', () => {
  writeDraft('szkic-a', 'tekst a');
  writeDraft('', 'nowa rozmowa');
  expect(readDraft('szkic-a')).toBe('tekst a');
  expect(readDraft('')).toBe('nowa rozmowa');
  expect(readDraft('szkic-b')).toBe('');
});

test('pusty tekst usuwa szkic', () => {
  writeDraft('szkic-a', 'tekst');
  writeDraft('szkic-a', '  ');
  expect(readDraft('szkic-a')).toBe('');
  expect(localStorage.getItem('lllm.drafts')).toBe(null);
});

test('szkic usuniętej rozmowy znika i nie wraca', () => {
  writeDraft('usunieta', 'tajne');
  forgetDraft('usunieta');
  writeDraft('usunieta', 'tajne');
  expect(readDraft('usunieta')).toBe('');
});

test('zostaje najwyżej 50 ostatnich szkiców, uszkodzony zapis nie przeszkadza', () => {
  for (let i = 0; i < 60; i++) writeDraft(`s${i}`, `t${i}`);
  expect(readDraft('s9')).toBe('');
  expect(readDraft('s10')).toBe('t10');
  expect(readDraft('s59')).toBe('t59');
  localStorage.setItem('lllm.drafts', '{zepsute');
  expect(readDraft('s59')).toBe('');
  writeDraft('x', 'y');
  expect(readDraft('x')).toBe('y');
});
