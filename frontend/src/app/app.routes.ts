import { Routes } from '@angular/router';
import { WorkspaceComponent } from './features/chat/workspace.component';

// The chat workspace (one or more chats side by side) is the only page. Ustawienia (with Pamięć, MCP and Statystyki) is a window over it,
// opened by `AppState.openSettings` and loaded on first use (`@defer` in app.html).
export const routes: Routes = [
  { path: '', pathMatch: 'full', redirectTo: 'chat' },
  { path: 'chat', component: WorkspaceComponent },
  { path: '**', redirectTo: 'chat' },
];
