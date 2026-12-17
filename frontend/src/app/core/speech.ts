import { Injectable, signal } from '@angular/core';
import { currentLanguage } from './i18n/i18n';

const BLOCKS = 'p, li, h1, h2, h3, h4, h5, h6, tr, blockquote, dt, dd';

/** What is read aloud from an answer (its rendered HTML), piece by piece: no code or formulas. */
export function speakable(html: string): string[] {
  const page = new DOMParser().parseFromString(html, 'text/html').body;
  page.querySelectorAll('pre, svg, math, button, style, .code-block').forEach((el) => el.remove());
  page.querySelectorAll('br').forEach((el) => el.replaceWith('\n'));
  page.querySelectorAll('td, th').forEach((el) => el.append(', '));
  page.querySelectorAll(BLOCKS).forEach((el) => {
    el.prepend('\n');
    el.append('\n');
  });
  return (page.textContent ?? '')
    .split('\n')
    .map((line) => line.replace(/\s+/g, ' ').replace(/,\s*$/, '').trim())
    .filter((line) => /[\p{L}\p{N}]/u.test(line));
}

/** Language of a text as far as the choice of a voice needs it. */
export function languageOf(text: string, interfaceLanguage: string): string {
  if (/[ąćęłńóśźż]/i.test(text)) return 'pl';
  const english = text.match(/\b(the|and|is|are|of|to|with|for|this|that)\b/gi)?.length ?? 0;
  return english * 12 > text.split(/\s+/).length ? 'en' : interfaceLanguage.slice(0, 2);
}

/** The chosen voice, else one for the language; only voices that work on this computer. */
export function pickVoice(
  voices: SpeechSynthesisVoice[],
  saved: string,
  language: string,
): SpeechSynthesisVoice | null {
  const local = voices.filter((v) => v.localService);
  const fits = local.filter((v) => v.lang.toLowerCase().startsWith(language));
  // The saved voice reads its own language; another one gets a voice that can pronounce it.
  return (
    fits.find((v) => v.name === saved) ?? fits[0] ?? local.find((v) => v.name === saved) ?? null
  );
}

/** Reads answers aloud with the voices installed in the system; nothing leaves the computer. */
@Injectable({ providedIn: 'root' })
export class SpeechService {
  private readonly engine = window.speechSynthesis;

  /** Voices that work without the internet. */
  readonly voices = signal<SpeechSynthesisVoice[]>([]);
  /** What is being read (the key given to `toggle`). */
  readonly reading = signal<string | null>(null);

  constructor() {
    const load = () =>
      this.voices.set((this.engine?.getVoices() ?? []).filter((v) => v.localService));
    load();
    this.engine?.addEventListener?.('voiceschanged', load);
  }

  /** Reads the answer (with the voice from the settings), or stops when it is the one being read. */
  toggle(key: string, html: string, savedVoice: string): void {
    const again = this.reading() === key;
    this.stop();
    if (again) return;
    const parts = speakable(html);
    if (!parts.length) return;
    const voice = pickVoice(
      this.voices(),
      savedVoice,
      languageOf(parts.join(' '), currentLanguage()),
    );
    this.reading.set(key);
    parts.forEach((text, i) => {
      const piece = new SpeechSynthesisUtterance(text);
      if (voice) {
        piece.voice = voice;
        piece.lang = voice.lang;
      }
      const end = () => this.reading() === key && this.reading.set(null);
      if (i === parts.length - 1) piece.onend = end;
      piece.onerror = (e) => e.error !== 'canceled' && e.error !== 'interrupted' && end();
      this.engine.speak(piece);
    });
  }

  stop(): void {
    this.reading.set(null);
    this.engine?.cancel();
  }
}
