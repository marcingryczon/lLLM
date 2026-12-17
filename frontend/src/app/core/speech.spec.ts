import { TestBed } from '@angular/core/testing';
import { afterEach, expect, test, vi } from 'vitest';
import { languageOf, pickVoice, speakable, SpeechService } from './speech';

const voice = (name: string, lang: string, localService = true) =>
  ({ name, lang, localService }) as SpeechSynthesisVoice;
const VOICES = [
  voice('Zira', 'en-US'),
  voice('Online', 'pl-PL', false),
  voice('Paulina', 'pl-PL'),
  voice('Adam', 'pl-PL'),
];

afterEach(() => vi.restoreAllMocks());

test('czytany jest tekst, bez kodu i znaczników', () => {
  const html =
    '<h2>Wynik</h2><p>Zmień <code>a</code><br>teraz</p><pre><code>let x = 1;</code></pre>' +
    '<ul><li>Jeden<ul><li>Dwa</li></ul></li></ul><table><tr><td>A</td><td>1</td></tr></table><p>—</p>';
  expect(speakable(html)).toEqual(['Wynik', 'Zmień a', 'teraz', 'Jeden', 'Dwa', 'A, 1']);
});

test('głos pasuje do języka tekstu i działa bez internetu', () => {
  expect(languageOf('Dodałem test do koszyka, działa.', 'en')).toBe('pl');
  expect(languageOf('The test is ready and the cart works.', 'pl')).toBe('en');
  expect(languageOf('Gotowe', 'pl')).toBe('pl');
  expect(pickVoice(VOICES, '', 'pl')?.name).toBe('Paulina');
  expect(pickVoice(VOICES, 'Adam', 'pl')?.name).toBe('Adam');
  expect(pickVoice(VOICES, 'Adam', 'en')?.name).toBe('Zira');
  expect(pickVoice(VOICES, 'Online', 'pl')?.name, 'never an online voice').toBe('Paulina');
  expect(pickVoice([], '', 'pl')).toBeNull();
});

test('drugie kliknięcie przestaje czytać; po końcu przycisk wraca', () => {
  const said: SpeechSynthesisUtterance[] = [];
  vi.spyOn(window.speechSynthesis, 'speak').mockImplementation((u) => void said.push(u));
  const cancel = vi.spyOn(window.speechSynthesis, 'cancel').mockImplementation(() => {});
  const speech = TestBed.inject(SpeechService);
  speech.toggle('1', '<p>Raz</p><p>Dwa</p>', '');
  expect(said.map((u) => u.text)).toEqual(['Raz', 'Dwa']);
  expect(speech.reading()).toBe('1');
  speech.toggle('1', '<p>Raz</p>', '');
  expect(speech.reading()).toBeNull();
  expect(cancel).toHaveBeenCalled();
  speech.toggle('2', '<p>Trzy</p>', '');
  said.at(-1)!.onend?.(new Event('end') as SpeechSynthesisEvent);
  expect(speech.reading()).toBeNull();
});
