import type { ReleaseNotes } from './types';
import { Injectable, signal } from '@angular/core';
import { TauriService } from './tauri.service';
import type { AvailableUpdate } from './types';

export type UpdateState =
  | 'idle'
  | 'checking'
  | 'available'
  | 'current'
  | 'error'
  | 'downloading'
  | 'downloaded'
  | 'installing';

/**
 * New versions from the user's update server (Ustawienia → Aktualizacje), shared by the title bar
 * chip and the settings tab. One instance for the whole app.
 */
@Injectable({ providedIn: 'root' })
export class UpdateModel {
  readonly state = signal<UpdateState>('idle');
  readonly currentVersion = signal<string | null>(null);
  readonly available = signal<AvailableUpdate | null>(null);
  readonly error = signal<string | null>(null);
  /** Version fetched by „Pobierz”, waiting for „Zainstaluj” (null = nothing downloaded). */
  readonly downloaded = signal<string | null>(null);
  /** Download progress 0–1 while downloading or installing (null = unknown or not downloading). */
  readonly progress = signal<number | null>(null);
  /** When the last check finished. */
  readonly checkedAt = signal<Date | null>(null);

  constructor(private readonly tauri: TauriService) {}

  /** The installed version, without asking the update server. */
  /** Every version's notes (built-in changelog), newest first — "Co nowego" at any time. */
  history(): Promise<ReleaseNotes[]> {
    return this.tauri.releaseHistory();
  }

  async loadVersion(): Promise<void> {
    this.currentVersion.set(await this.tauri.appVersion());
  }

  /** `quiet` (the check at start): a failure leaves no message behind. */
  async check(opts: { quiet?: boolean } = {}): Promise<void> {
    if (this.busy()) return;
    this.state.set('checking');
    this.error.set(null);
    try {
      const s = await this.tauri.checkUpdate();
      this.currentVersion.set(s.currentVersion);
      this.available.set(s.available ?? null);
      const ready = !!s.available && s.available.version === this.downloaded();
      if (!ready) this.downloaded.set(null);
      this.state.set(ready ? 'downloaded' : s.available ? 'available' : 'current');
      this.checkedAt.set(new Date());
    } catch (e) {
      if (opts.quiet) {
        this.state.set('idle');
      } else {
        this.error.set(String(e));
        this.state.set('error');
      }
    }
  }

  /** Checking, downloading or installing: the buttons wait. */
  busy(): boolean {
    const st = this.state();
    return st === 'checking' || st === 'downloading' || st === 'installing';
  }

  /** „Pobierz”: downloads (signature checked) without installing; „Zainstaluj” finishes it. */
  async download(): Promise<void> {
    if (!this.available() || this.busy()) return;
    this.state.set('downloading');
    try {
      const version = await this.withProgress(() => this.tauri.downloadUpdate());
      this.downloaded.set(version);
      this.state.set('downloaded');
    } catch (e) {
      this.error.set(String(e));
      this.state.set('available');
    }
  }

  /**
   * Installs (the version already downloaded, or downloads it first); on success the app
   * restarts, so this resolves only after a failure.
   */
  async install(): Promise<void> {
    if (!this.available() || this.busy()) return;
    const staged = this.downloaded() !== null;
    this.state.set('installing');
    try {
      await this.withProgress(() =>
        staged ? this.tauri.installDownloadedUpdate() : this.tauri.installUpdate(),
      );
    } catch (e) {
      this.error.set(String(e));
      this.downloaded.set(null);
      this.state.set('available');
    }
  }

  private async withProgress<T>(run: () => Promise<T>): Promise<T> {
    this.error.set(null);
    this.progress.set(null);
    const unlisten = await this.tauri.onUpdateProgress((p) =>
      this.progress.set(p.total ? Math.min(1, p.downloaded / p.total) : null),
    );
    try {
      return await run();
    } finally {
      unlisten();
      this.progress.set(null);
    }
  }
}
