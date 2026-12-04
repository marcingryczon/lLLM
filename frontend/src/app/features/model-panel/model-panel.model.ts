import { signal } from '@angular/core';
import { TauriService } from '../../core/tauri.service';
import type { ServerModels } from '../../core/types';

/** "Model na serwerze" (TabbyAPI): what is loaded, what can be loaded, load/unload. */
export class ModelPanelModel {
  /** `null` until read, or when the server cannot manage models. */
  readonly models = signal<ServerModels | null>(null);
  readonly error = signal<string | null>(null);
  /** Model being loaded (or `''` while unloading). */
  readonly busy = signal<string | null>(null);

  constructor(private readonly tauri: TauriService) {}

  async refresh(): Promise<void> {
    try {
      this.models.set(await this.tauri.serverModels());
      this.error.set(null);
    } catch (e) {
      this.models.set(null);
      this.error.set(String(e));
    }
  }

  /** Loads `name`; `true` when it worked (the caller then makes it the chat's model). */
  async load(name: string): Promise<boolean> {
    this.busy.set(name);
    this.error.set(null);
    try {
      await this.tauri.loadModel(name);
      await this.refresh();
      return true;
    } catch (e) {
      this.error.set(String(e));
      return false;
    } finally {
      this.busy.set(null);
    }
  }

  async unload(): Promise<void> {
    this.busy.set('');
    this.error.set(null);
    try {
      await this.tauri.unloadModel();
      await this.refresh();
    } catch (e) {
      this.error.set(String(e));
    } finally {
      this.busy.set(null);
    }
  }
}
