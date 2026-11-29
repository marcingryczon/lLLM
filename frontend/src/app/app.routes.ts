import { Routes } from '@angular/router';
import { ChatComponent } from './features/chat/chat.component';
import { McpComponent } from './features/mcp/mcp.component';
import { SettingsComponent } from './features/settings/settings.component';

export const routes: Routes = [
  { path: '', pathMatch: 'full', redirectTo: 'chat' },
  { path: 'chat', component: ChatComponent },
  { path: 'settings', component: SettingsComponent },
  { path: 'mcp', component: McpComponent },
];
