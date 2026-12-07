import { Routes } from '@angular/router';
import { ChatComponent } from './features/chat/chat.component';

// The chat is the only page. Ustawienia (with Pamięć, MCP and Statystyki) is a window over it,
// opened by `AppState.openSettings` and loaded on first use (`@defer` in app.html).
export const routes: Routes = [
  { path: '', pathMatch: 'full', redirectTo: 'chat' },
  { path: 'chat', component: ChatComponent },
  { path: '**', redirectTo: 'chat' },
];
