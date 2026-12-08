import { bootstrapApplication } from '@angular/platform-browser';
import { appConfig } from './app/app.config';
import { App } from './app/app';
import { preloadLanguage, startLanguage } from './app/core/i18n/i18n';

// The quick-ask window (global shortcut / tray) loads the same page with `?quick`; its own small
// root comes in a separate chunk.
const quick = new URLSearchParams(location.search).has('quick');

// The language file is loaded first, so the first frame is already in the right language.
const language = startLanguage();
document.documentElement.lang = language;
preloadLanguage(language)
  .catch(() => {})
  .then(() =>
    quick
      ? import('./app/features/quick/quick-ask.component').then((m) =>
          bootstrapApplication(m.QuickAskComponent),
        )
      : bootstrapApplication(App, appConfig),
  )
  .catch((err) => console.error(err));
