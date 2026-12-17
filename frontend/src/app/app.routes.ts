import { Routes } from '@angular/router';
import { loadRichText } from './core/rich-text';

// The chat workspace (one or more chats side by side) is the only page. Ustawienia (with Pamięć, MCP and Statystyki) is a window over it,
// opened by `AppState.openSettings` and loaded on first use (`@defer` in app.html). The workspace is its own
// chunk too, so the app shell (title bar, sidebar) paints before the chat code arrives.
export const routes: Routes = [
  { path: '', pathMatch: 'full', redirectTo: 'chat' },
  {
    path: 'chat',
    // Code colors and formulas first: an answer is rendered once and kept (`ChatComponent.render`).
    loadComponent: () =>
      Promise.all([
        import('./features/chat/workspace.component'),
        loadRichText().catch(() => {}),
      ]).then(([m]) => m.WorkspaceComponent),
  },
  { path: '**', redirectTo: 'chat' },
];
