import { computed, Injectable, signal } from '@angular/core';
import { modKey } from '../platform';
import { Dictionary, ENGLISH, LANGUAGES } from './languages';

export type TranslateParams = Readonly<Record<string, string | number>>;

/** The setting value that follows the system language. */
export const SYSTEM_LANGUAGE = 'system';

/** Dictionaries loaded so far (shared by every service instance, so tests can preload one). */
const loaded = new Map<string, Dictionary>([['en', ENGLISH]]);

/** The system's preferred languages; tests replace them with `setSystemLanguages`. */
let systemLanguages: readonly string[] =
  typeof navigator === 'undefined' ? [] : (navigator.languages ?? [navigator.language]);

export function setSystemLanguages(langs: readonly string[]): void {
  systemLanguages = langs;
}

/**
 * The language to show: the setting when it names a known language, otherwise the first known
 * system language (the full tag `pt-BR` first, then the bare language `pt`), otherwise English.
 */
export function resolveLanguage(
  setting: string,
  system: readonly string[],
  known: readonly string[] = LANGUAGES.map((l) => l.code),
): string {
  const find = (tag: string) => {
    const t = tag.toLowerCase();
    return (
      known.find((k) => k.toLowerCase() === t) ??
      known.find((k) => k.toLowerCase() === t.split('-')[0])
    );
  };
  if (setting && setting !== SYSTEM_LANGUAGE) {
    const exact = known.find((k) => k.toLowerCase() === setting.toLowerCase());
    if (exact) return exact;
  }
  for (const tag of system) {
    const hit = find(tag);
    if (hit) return hit;
  }
  return 'en';
}

/** `{name}` from `params`; `{mod}` is the shortcut modifier of this system. */
const fill = (text: string, params?: TranslateParams) =>
  text.replace(/\{(\w+)\}/g, (all, name: string) =>
    String(params?.[name] ?? (name === 'mod' ? modKey() : all)),
  );

function lookup(lang: string, dict: Dictionary, key: string, count: unknown): string | undefined {
  if (typeof count === 'number') {
    const rule = new Intl.PluralRules(lang).select(count);
    return dict[`${key}.${rule}`] ?? dict[`${key}.other`] ?? dict[key];
  }
  return dict[key];
}

/** `key` in `dict` (plural form by `params.count`), else in English, else the key itself. */
export function translate(
  lang: string,
  dict: Dictionary,
  fallback: Dictionary,
  key: string,
  params?: TranslateParams,
): string {
  const count = params?.['count'];
  const text = lookup(lang, dict, key, count) ?? lookup('en', fallback, key, count) ?? key;
  return fill(text, params);
}

/** The last language on screen, so the next start shows it before the settings load. */
export const LANGUAGE_KEY = 'lllm.language';

/** The language to start in: the one stored by the last run, else the system language. */
export function startLanguage(): string {
  const stored = globalThis.localStorage?.getItem(LANGUAGE_KEY);
  return stored && LANGUAGES.some((l) => l.code === stored)
    ? stored
    : resolveLanguage(SYSTEM_LANGUAGE, systemLanguages);
}

/** Loads a language file once (unknown codes load nothing). */
export async function preloadLanguage(code: string): Promise<Dictionary> {
  const known = loaded.get(code);
  if (known) return known;
  const lang = LANGUAGES.find((l) => l.code === code);
  const dict = lang ? await lang.load() : ENGLISH;
  loaded.set(code, dict);
  return dict;
}

function startState(): { code: string; dict: Dictionary } {
  const code = startLanguage();
  const dict = loaded.get(code);
  return dict ? { code, dict } : { code: 'en', dict: ENGLISH };
}

/** The language on screen: one per window, shared by the service, the pipe and plain functions. */
const current = signal(startState());

/** Back to the start language (the stored one or the system one) — used between unit tests. */
export function restartLanguage(): void {
  current.set(startState());
}

/** Code of the language on screen (`en`, `pl`, …); also the locale for `Intl` formatting. */
export const currentLanguage = computed(() => current().code);

/**
 * Text of `key` in the language on screen. Reads a signal, so a template, `computed` or effect
 * using it repaints when the language changes. For plain functions and models made with `new`.
 */
export function t(key: string, params?: TranslateParams): string {
  const { code, dict } = current();
  return translate(code, dict, ENGLISH, key, params);
}

/** Switches to the language of a setting (`system` or a code); the UI repaints at once. */
export async function useLanguage(setting: string): Promise<void> {
  const code = resolveLanguage(setting, systemLanguages);
  const dict = await preloadLanguage(code);
  current.set({ code, dict });
  globalThis.localStorage?.setItem(LANGUAGE_KEY, code);
  // screen readers pick their voice from it
  if (globalThis.document) document.documentElement.lang = code;
}

/** The interface language (mockup `Ustawienia v24`) for components: the same state as `t()`. */
@Injectable({ providedIn: 'root' })
export class I18nService {
  readonly lang = currentLanguage;
  readonly locale = currentLanguage;
  /** The language "system" resolves to — shown as „Systemowy (Polski)”. */
  readonly systemLanguage = () => resolveLanguage(SYSTEM_LANGUAGE, systemLanguages);
  readonly use = useLanguage;
  readonly t = t;
}

/** A number in the language on screen; `digits` fixes the fraction digits ("0,4" in Polish). */
export function fmt(n: number, digits?: number): string {
  return n.toLocaleString(
    currentLanguage(),
    digits == null ? undefined : { minimumFractionDigits: digits, maximumFractionDigits: digits },
  );
}
