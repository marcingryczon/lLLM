import { expect, test } from 'vitest';
import { TestBed } from '@angular/core/testing';
import { Component } from '@angular/core';
import { render, screen } from '@testing-library/angular';
import {
  I18nService,
  LANGUAGE_KEY,
  preloadLanguage,
  resolveLanguage,
  startLanguage,
  translate,
  fmt,
  useLanguage,
} from './i18n';
import { TranslatePipe } from './translate.pipe';
import { LANGUAGES } from './languages';

const en = {
  'a.hello': 'Hello {name}',
  'a.files.one': '{count} file',
  'a.files.other': '{count} files',
  'a.only-en': 'Only in English',
};
const pl = {
  'a.hello': 'Cześć {name}',
  'a.files.one': '{count} plik',
  'a.files.few': '{count} pliki',
  'a.files.many': '{count} plików',
  'a.files.other': '{count} pliku',
};

test('język: ustawienie wygrywa, „system” bierze pierwszy znany język systemu (pełny tag, potem sam język), inaczej angielski', () => {
  const known = ['en', 'pl', 'pt-BR'];
  expect(resolveLanguage('pl', ['en-US'], known)).toBe('pl');
  expect(resolveLanguage('system', ['pl-PL', 'en-US'], known)).toBe('pl');
  expect(resolveLanguage('system', ['pt-BR'], known)).toBe('pt-BR');
  expect(resolveLanguage('system', ['de-DE', 'fr'], known)).toBe('en');
  expect(resolveLanguage('system', ['de-DE', 'PL'], known), 'case is ignored').toBe('pl');
  expect(resolveLanguage('xx', ['pl-PL'], known), 'an unknown code falls back to system').toBe(
    'pl',
  );
  expect(resolveLanguage('', [], known)).toBe('en');
});

test('tłumaczenie: parametry, polska liczba mnoga przez Intl.PluralRules, brakujący klucz po angielsku, nieznany = klucz', () => {
  expect(translate('pl', pl, en, 'a.hello', { name: 'Ala' })).toBe('Cześć Ala');
  expect(translate('pl', pl, en, 'a.files', { count: 1 })).toBe('1 plik');
  expect(translate('pl', pl, en, 'a.files', { count: 3 })).toBe('3 pliki');
  expect(translate('pl', pl, en, 'a.files', { count: 12 })).toBe('12 plików');
  expect(translate('pl', pl, en, 'a.files', { count: 22 })).toBe('22 pliki');
  expect(translate('en', en, en, 'a.files', { count: 5 })).toBe('5 files');
  expect(translate('pl', pl, en, 'a.only-en')).toBe('Only in English');
  expect(translate('pl', pl, en, 'a.missing')).toBe('a.missing');
  expect(translate('pl', pl, en, 'a.hello'), 'a missing parameter stays visible').toBe(
    'Cześć {name}',
  );
});

test('lista języków: angielski i polski z nazwami we własnym języku', () => {
  expect(LANGUAGES.map((l) => [l.code, l.name])).toEqual([
    ['en', 'English'],
    ['pl', 'Polski'],
  ]);
});

test('start bez mignięcia: ostatni język zostaje w localStorage i jest językiem startowym', async () => {
  expect(startLanguage(), 'nothing stored = system language').toBe('pl');
  const i18n = TestBed.inject(I18nService);
  await i18n.use('en');
  expect(localStorage.getItem(LANGUAGE_KEY)).toBe('en');
  expect(startLanguage()).toBe('en');
  expect(new I18nService().lang(), 'a new window starts in it').toBe('en');
  localStorage.setItem(LANGUAGE_KEY, 'xx');
  expect(startLanguage(), 'an unknown stored code is ignored').toBe('pl');
});

test('serwis: use() ładuje plik języka i przełącza t() od razu; pipe | t odświeża szablon', async () => {
  await preloadLanguage('en');
  @Component({
    imports: [TranslatePipe],
    template: `<p>{{ 'settings.language' | t }}</p>`,
  })
  class Host {}
  await render(Host);
  const i18n = TestBed.inject(I18nService);
  await i18n.use('en');
  expect(i18n.lang()).toBe('en');
  expect(await screen.findByText('Language')).toBeTruthy();
  await i18n.use('pl');
  expect(i18n.lang()).toBe('pl');
  expect(i18n.t('settings.language')).toBe('Język');
  expect(await screen.findByText('Język')).toBeTruthy();
  expect(i18n.locale()).toBe('pl');
});

test('fmt: liczby w bieżącym języku', async () => {
  expect(fmt(0.4, 1)).toBe('0,4');
  expect(fmt(14811)).toBe('14 811');
  await useLanguage('en');
  expect(fmt(0.4, 1)).toBe('0.4');
  expect(fmt(14811)).toBe('14,811');
});

test('<html lang> follows the language, so a screen reader reads the page in the right voice', async () => {
  await useLanguage('pl');
  expect(document.documentElement.lang).toBe('pl');
  await useLanguage('en');
  expect(document.documentElement.lang).toBe('en');
});
