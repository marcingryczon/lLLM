import { ApplicationConfig, provideBrowserGlobalErrorListeners } from '@angular/core';
import { provideRouter, RouteReuseStrategy } from '@angular/router';
import { ChatReuseStrategy } from './core/chat-reuse.strategy';
import { routes } from './app.routes';

export const appConfig: ApplicationConfig = {
  providers: [
    provideBrowserGlobalErrorListeners(),
    provideRouter(routes),
    // the chat stays alive while another tab is open (a reply in flight keeps its live view)
    { provide: RouteReuseStrategy, useClass: ChatReuseStrategy },
  ],
};
