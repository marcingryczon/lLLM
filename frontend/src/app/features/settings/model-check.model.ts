import { signal } from '@angular/core';
import type { AppState } from '../../core/app-state';
import type { TauriService } from '../../core/tauri.service';
import type { AppSettings, ModelCheck, Part, ProbeItem } from '../../core/types';

/**
 * The voluntary check of a model (Ustawienia → Połączenie): runs `probe_model`, shows each row
 * (what was sent, what was seen, the verdict) and keeps a verdict only when the user confirms it
 * or sets it by hand (`set_model_check`); „Zapomnij” drops everything known about the model.
 */
export class ModelCheckModel {
  readonly running = signal(false);
  /** Rows of the last check (`null` = not run yet). */
  readonly rows = signal<ProbeItem[] | null>(null);
  /** Verdicts the user confirmed for this model on the active server. */
  readonly confirmed = signal<ModelCheck[]>([]);
  readonly error = signal<string | null>(null);

  constructor(
    private readonly tauri: TauriService,
    private readonly state: AppState,
  ) {}

  /** Reads what was confirmed for `model` before. */
  async load(model: string): Promise<void> {
    try {
      this.confirmed.set((await this.tauri.modelCapabilities(model)).confirmed);
    } catch {
      this.confirmed.set([]);
    }
  }

  async run(model: string): Promise<void> {
    this.running.set(true);
    this.error.set(null);
    try {
      this.rows.set(await this.tauri.probeModel(model));
    } catch (e) {
      this.rows.set(null);
      this.error.set(String(e));
    } finally {
      this.running.set(false);
    }
  }

  /** The kept verdict about `part` (`null` = nothing kept). */
  savedOf(part: Part): boolean | null {
    return this.confirmed().find((c) => c.part === part)?.works ?? null;
  }

  /** What „Przyjmij” would keep for `row`; `null` = nothing to accept (unknown, or the base row). */
  acceptable(row: ProbeItem): boolean | null {
    if (row.part === 'answer' || row.verdict === 'unknown') return null;
    return row.verdict === 'works';
  }

  /** Keeps (`true`/`false`) or forgets (`null`) the verdict about `part`. */
  async set(model: string, part: Part, works: boolean | null): Promise<void> {
    await this.change(model, () => this.tauri.setModelCheck(model, part, works));
  }

  async forget(model: string): Promise<void> {
    await this.change(model, () => this.tauri.forgetModelChecks(model));
  }

  /** Saves through `save`, then shows the settings and the verdicts as they are now. */
  private async change(model: string, save: () => Promise<AppSettings>): Promise<void> {
    try {
      this.state.setSettings(await save());
      this.error.set(null);
    } catch (e) {
      this.error.set(String(e));
    }
    await this.load(model);
  }
}
