import { Routes } from '@angular/router';
import { ChatComponent } from './features/chat/chat.component';

// The chat is the start screen; the other views load on first visit (keeps the initial bundle small).
export const routes: Routes = [
  { path: '', pathMatch: 'full', redirectTo: 'chat' },
  { path: 'chat', component: ChatComponent },
  { path: 'memory', loadComponent: () => import('./features/memory/memory.component').then(m => m.MemoryComponent) },
  { path: 'settings', loadComponent: () => import('./features/settings/settings.component').then(m => m.SettingsComponent) },
  { path: 'mcp', loadComponent: () => import('./features/mcp/mcp.component').then(m => m.McpComponent) },
  { path: 'stats', loadComponent: () => import('./features/stats/stats.component').then(m => m.StatsComponent) },
];
