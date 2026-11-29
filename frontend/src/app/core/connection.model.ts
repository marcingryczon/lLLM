import { computed, Injectable, signal } from '@angular/core';
import { TauriService } from './tauri.service';
import type { ConnectionParams, ConnectionStatus } from './types';

export type ConnectionState = 'unknown' | 'checking' | 'ok' | 'error';

/**
 * Model endpoint reachability, shared by the title bar, the empty chat state
 * and the settings form. One instance for the whole app.
 */
@Injectable({ providedIn: 'root' })
export class ConnectionModel {
  readonly status = signal<ConnectionStatus | null>(null);
  readonly checking = signal(false);

  readonly state = computed<ConnectionState>(() => {
    if (this.checking()) return 'checking';
    const s = this.status();
    if (!s) return 'unknown';
    return s.ok ? 'ok' : 'error';
  });

  constructor(private readonly tauri: TauriService) {}

  /** Probes the saved endpoint, or `params` (unsaved values from the settings form). */
  async check(params?: ConnectionParams): Promise<ConnectionStatus> {
    this.checking.set(true);
    let result: ConnectionStatus;
    try {
      result = await this.tauri.testConnection(params);
    } catch (e) {
      result = {
        ok: false,
        message: e instanceof Error ? e.message : String(e),
        models: [],
        status: null,
        latencyMs: null,
      };
    }
    this.status.set(result);
    this.checking.set(false);
    return result;
  }
}
