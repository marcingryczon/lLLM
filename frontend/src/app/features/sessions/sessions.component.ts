import { Component } from '@angular/core';
import { CommonModule } from '@angular/common';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import { SessionsModel } from './sessions.model';

@Component({
  selector: 'app-sessions',
  standalone: true,
  imports: [CommonModule],
  templateUrl: './sessions.component.html',
  styleUrl: './sessions.component.scss',
})
export class SessionsComponent {
  readonly model = new SessionsModel();

  constructor(
    private readonly tauri: TauriService,
    private readonly state: AppState,
  ) {}

  async ngOnInit(): Promise<void> {
    const all = await this.tauri.listSessions();
    this.model.set(all);
  }

  async selection(id: string): Promise<void> {
    this.model.select(id);
    this.state.setSessionId(id);
  }

  async create(): Promise<void> {
    const s = await this.tauri.createSession('Nowa sesja');
    // SessionModel.set re-sorts, so plain concatenation is enough.
    this.model.set([...this.model.list(), s]);
    this.model.select(s.id);
    this.state.setSessionId(s.id);
  }

  async remove(id: string): Promise<void> {
    await this.tauri.deleteSession(id);
    this.model.remove(id);
    if (this.state.sessionId() === id) {
      this.state.setSessionId(null);
    }
  }

  /** Krótki format daty zgodny z makietą, np. "29 lis, 09:12". */
  fmt(ts: number): string {
    return new Date(ts).toLocaleString('pl-PL', {
      day: 'numeric',
      month: 'short',
      hour: '2-digit',
      minute: '2-digit',
    });
  }
}
