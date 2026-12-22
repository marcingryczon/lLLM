import { t } from './i18n/i18n';
import { modKey, setPlatform } from './platform';

const MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15';
const WINDOWS = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36';

afterEach(() => setPlatform(WINDOWS));

test('na macOS podpowiedzi mówią Cmd, gdzie indziej Ctrl', () => {
  setPlatform(MAC);
  expect(modKey()).toBe('Cmd');
  expect(t('app.settings')).toBe('Ustawienia (Cmd+,)');
  expect(t('chat.placeholder-busy')).toContain('Cmd+Enter');
  expect(t('sessions.row-hint')).toContain('Cmd+klik');

  setPlatform(WINDOWS);
  expect(modKey()).toBe('Ctrl');
  expect(t('app.settings')).toBe('Ustawienia (Ctrl+,)');
});

test('skrót globalny zostaje przy Ctrl także na macOS', () => {
  setPlatform(MAC);
  expect(t('settings.quick-shortcut-example')).toContain('Ctrl+Alt+Q');
});
