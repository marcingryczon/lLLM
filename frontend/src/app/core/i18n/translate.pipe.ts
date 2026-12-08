import { inject, Pipe, PipeTransform } from '@angular/core';
import { I18nService, TranslateParams } from './i18n';

/**
 * `{{ 'chat.send' | t }}` / `{{ 'chat.files' | t: { count: n } }}`. Not pure: the text changes
 * with the language signal while the key stays the same.
 */
@Pipe({ name: 't', pure: false })
export class TranslatePipe implements PipeTransform {
  private readonly i18n = inject(I18nService);

  transform(key: string, params?: TranslateParams): string {
    return this.i18n.t(key, params);
  }
}
