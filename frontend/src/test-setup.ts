// Unit tests look for elements by their Polish text and roles: the interface language in tests is Polish.
import { setPlatform } from './app/core/platform';
import { beforeEach } from 'vitest';
import {
  LANGUAGE_KEY,
  preloadLanguage,
  restartLanguage,
  setSystemLanguages,
} from './app/core/i18n/i18n';

setSystemLanguages(['pl']);
// Hints name Ctrl or Cmd by the system; the specs expect the Windows wording on every machine.
setPlatform('Windows');
await preloadLanguage('pl');
// a test that switches the language must not leave it for the next one
beforeEach(() => {
  localStorage.removeItem(LANGUAGE_KEY);
  // unsent text of one test must not show up in the next
  localStorage.removeItem('lllm.drafts');
  restartLanguage();
});
