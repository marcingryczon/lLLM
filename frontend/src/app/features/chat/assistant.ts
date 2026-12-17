import { currentLanguage, t } from '../../core/i18n/i18n';
import type { Assistant } from '../../core/types';

/** Second line of an assistant in the composer's "Asystent" menu: its model and agent mode. */
export function assistantLine(a: Assistant): string {
  return [
    a.model.trim() || t('assistant.chat-model'),
    t(
      a.agent === true
        ? 'assistant.agent'
        : a.agent === false
          ? 'assistant.no-agent'
          : 'assistant.chat-mode',
    ),
    a.temperature == null
      ? ''
      : t('assistant.temperature', {
          value: new Intl.NumberFormat(currentLanguage()).format(a.temperature),
        }),
    a.effort ? t('mode.effort-is', { level: a.effort }) : '',
  ]
    .filter(Boolean)
    .join(' · ');
}
