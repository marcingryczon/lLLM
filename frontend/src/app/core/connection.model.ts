import { computed, Injectable, signal } from '@angular/core';
import { TauriService } from './tauri.service';
import type { ConnectionParams, ConnectionStatus } from './types';

export type ConnectionState = 'unknown' | 'checking' | 'ok' | 'warn' | 'error';

/** The server answers, but the chat's model is not ready there. */
export interface ModelIssue {
  label: string;
  detail: string;
}

/**
 * Model endpoint reachability, shared by the title bar, the empty chat state
 * and the settings form. One instance for the whole app.
 */
@Injectable({ providedIn: 'root' })
export class ConnectionModel {
  readonly status = signal<ConnectionStatus | null>(null);
  readonly checking = signal(false);
  /** Result of `verifyModel` (null = ready, or nothing to check). */
  readonly modelIssue = signal<ModelIssue | null>(null);

  readonly state = computed<ConnectionState>(() => {
    if (this.checking()) return 'checking';
    const s = this.status();
    if (!s) return 'unknown';
    if (!s.ok) return 'error';
    return this.modelIssue() ? 'warn' : 'ok';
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

  /**
   * Is the chat's model ready on the connected server? It must be on the server's model list,
   * and on TabbyAPI also loaded (other servers have no `server_models` — the list is enough).
   */
  async verifyModel(model: string): Promise<void> {
    const status = this.status();
    if (!model || !status?.ok) {
      this.modelIssue.set(null);
      return;
    }
    if (status.models.length && !status.models.includes(model)) {
      this.modelIssue.set({
        label: 'model niedostępny na serwerze',
        detail: `Serwer nie zna modelu „${model}” — wybierz inny model w Ustawieniach.`,
      });
      return;
    }
    let loaded: string | null;
    try {
      loaded = (await this.tauri.serverModels()).loaded;
    } catch {
      this.modelIssue.set(null);
      return;
    }
    this.modelIssue.set(
      loaded === model
        ? null
        : {
            label: 'model nie jest załadowany',
            detail: loaded
              ? `Na serwerze jest załadowany „${loaded}”, a czat używa „${model}” — załaduj go z panelu modelu (kliknij nazwę modelu).`
              : `Na serwerze nie ma załadowanego modelu — załaduj „${model}” z panelu modelu (kliknij nazwę modelu).`,
          },
    );
  }
}
