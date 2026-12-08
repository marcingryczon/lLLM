import type { ReleaseNotes } from './types';
import { Injectable, signal } from '@angular/core';
import { TauriService } from './tauri.service';
import type { AvailableUpdate } from './types';

export type UpdateState = 'idle' | 'checking' | 'available' | 'current' | 'error' | 'installing';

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
  /** Download progress 0–1 while installing (null = unknown or not downloading). */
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
    if (this.state() === 'checking' || this.state() === 'installing') return;
    this.state.set('checking');
    this.error.set(null);
    try {
      const s = await this.tauri.checkUpdate();
      this.currentVersion.set(s.currentVersion);
      this.available.set(s.available ?? null);
      this.state.set(s.available ? 'available' : 'current');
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

  /** Downloads and installs; on success the app restarts, so this resolves only after a failure. */
  async install(): Promise<void> {
    if (!this.available() || this.state() === 'installing') return;
    this.state.set('installing');
    this.error.set(null);
    this.progress.set(null);
    const unlisten = await this.tauri.onUpdateProgress((p) =>
      this.progress.set(p.total ? Math.min(1, p.downloaded / p.total) : null),
    );
    try {
      await this.tauri.installUpdate();
    } catch (e) {
      this.error.set(String(e));
      this.state.set('available');
    } finally {
      unlisten();
      this.progress.set(null);
    }
  }
}
