import en from '../../../i18n/en.json';

/** Flat translation file: `"chat.send": "Wyślij"`, parameters as `{name}`, plurals as `key.one/.few/.many/.other`. */
export type Dictionary = Readonly<Record<string, string>>;

export interface Language {
  /** BCP 47 code, also the file name in `src/i18n/` (`pl` → `pl.json`). */
  code: string;
  /** The language's name in that language ("Polski", "English"). */
  name: string;
  load: () => Promise<Dictionary>;
}

/** English is the reference and the fallback: built in, every other file loads when needed. */
export const ENGLISH: Dictionary = en;

/**
 * Languages of the interface. A new language = `src/i18n/<code>.json` + one line here
 * (`scripts/i18n.test.mjs` checks the file has every key of `en.json`).
 */
export const LANGUAGES: readonly Language[] = [
  { code: 'en', name: 'English', load: async () => ENGLISH },
  {
    code: 'pl',
    name: 'Polski',
    load: () => import('../../../i18n/pl.json').then((m) => m.default),
  },
];
