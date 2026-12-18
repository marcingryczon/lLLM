import { computed, Injectable, OnDestroy, signal } from '@angular/core';
import { TauriService } from './tauri.service';
import type { ConnectionParams, ConnectionStatus } from './types';
import { t } from './i18n/i18n';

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
export class ConnectionModel implements OnDestroy {
  readonly status = signal<ConnectionStatus | null>(null);
  readonly checking = signal(false);
  /** `status` is about the saved endpoint (not a test of unsaved values from the settings form). */
  private readonly ofSaved = signal(false);
  /** The saved endpoint's status is known and fresh (no check running): the model can be verified. */
  readonly savedReady = computed(
    () => this.ofSaved() && !this.checking() && this.status()?.ok === true,
  );
  /** Result of `verifyModel` (null = ready, or nothing to check). */
  readonly modelIssue = signal<ModelIssue | null>(null);

  readonly state = computed<ConnectionState>(() => {
    if (this.checking()) return 'checking';
    const s = this.status();
    if (!s) return 'unknown';
    if (!s.ok) return 'error';
    return this.modelIssue() ? 'warn' : 'ok';
  });

  /** Checking again by itself after the connection was lost. */
  readonly retrying = signal(false);
  /** It kept failing for the whole retry time (the user can still check by hand). */
  readonly gaveUp = signal(false);
  private retryEveryMs = 5000;
  private retryForMs = 300_000;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private retryStarted = 0;
  /** Number of the latest probe: only its answer sets the state. */
  private probes = 0;

  constructor(private readonly tauri: TauriService) {}

  /** From the settings: every `intervalMs` (0 = never) for at most `maxS` seconds (0 = no limit). */
  setRetry(intervalMs: number, maxS: number): void {
    this.retryEveryMs = Math.max(0, intervalMs);
    this.retryForMs = Math.max(0, maxS) * 1000;
  }

  /**
   * Probes the saved endpoint, or `params` (unsaved values from the settings form). A failed
   * probe of the saved endpoint starts checking again every `intervalMs` until it answers or the
   * retry time runs out; those checks are quiet (the state stays "error", no "sprawdzanie…").
   */
  async check(params?: ConnectionParams): Promise<ConnectionStatus> {
    this.stopRetry();
    this.gaveUp.set(false);
    const asked = this.probes + 1;
    const result = await this.probe(params, false);
    // A newer check (another connection) answers for the state; this one only for its caller.
    if (asked !== this.probes) return result;
    if (!params && !result.ok && this.retryEveryMs > 0) {
      this.retryStarted = Date.now();
      this.retrying.set(true);
      this.scheduleRetry();
    }
    return result;
  }

  private scheduleRetry(): void {
    this.retryTimer = setTimeout(async () => {
      this.retryTimer = null;
      const result = await this.probe(undefined, true);
      if (!this.retrying()) return;
      if (result.ok) {
        this.retrying.set(false);
      } else if (
        this.retryForMs > 0 &&
        Date.now() - this.retryStarted + this.retryEveryMs > this.retryForMs
      ) {
        this.retrying.set(false);
        this.gaveUp.set(true);
      } else {
        this.scheduleRetry();
      }
    }, this.retryEveryMs);
  }

  ngOnDestroy(): void {
    this.stopRetry();
  }

  private stopRetry(): void {
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = null;
    this.retrying.set(false);
  }

  private async probe(
    params: ConnectionParams | undefined,
    quiet: boolean,
  ): Promise<ConnectionStatus> {
    if (!quiet) this.checking.set(true);
    const asked = ++this.probes;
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
    // A late answer about the connection used before a newer check is dropped.
    if (asked !== this.probes) return result;
    this.status.set(result);
    this.ofSaved.set(!params);
    this.checking.set(false);
    return result;
  }

  /**
   * Is the chat's model ready on the connected server? It must be known to the server (`/models`,
   * or TabbyAPI's model list) and, on TabbyAPI, loaded. A typed name the server does not know is
   * replaced when the server has one obvious model (TabbyAPI's loaded one, or the only one listed):
   * the returned name is what the chat should use instead (`null` = keep the current one).
   */
  async verifyModel(model: string): Promise<string | null> {
    const status = this.status();
    // Another server's answer (a form test) says nothing about the saved one.
    if (!model || !status?.ok || !this.ofSaved()) {
      this.modelIssue.set(null);
      return null;
    }
    // TabbyAPI only; other servers have no model management (the list is all we know).
    const managed = await this.tauri.serverModels().catch(() => null);
    const known = new Set([...status.models, ...(managed?.available ?? [])]);
    if (!known.has(model)) {
      const replacement = managed
        ? managed.loaded
        : status.models.length === 1
          ? status.models[0]
          : null;
      if (replacement) {
        this.modelIssue.set(null);
        return replacement;
      }
      this.modelIssue.set({
        label: t('conn.model-unknown'),
        detail: t('conn.model-unknown-detail', { model }),
      });
      return null;
    }
    const loaded = managed ? managed.loaded : model;
    this.modelIssue.set(
      loaded === model
        ? null
        : {
            label: t('conn.model-not-loaded'),
            detail: loaded
              ? t('conn.other-model-loaded', { loaded, model })
              : t('conn.nothing-loaded', { model }),
          },
    );
    return null;
  }
}
