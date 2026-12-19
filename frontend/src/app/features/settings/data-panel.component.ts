import { Component, inject, OnInit, signal } from '@angular/core';
import { AppState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';
import type { BackupInfo, CopyInfo, ImportParts } from '../../core/types';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { SettingsModel } from './settings.model';
import { backupLine, importSummary, nextBackup } from './data';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { currentLanguage, t } from '../../core/i18n/i18n';

type Part = keyof ImportParts;

/** Ustawienia → Dane: export/import to a JSON file and ZIP copies of the database (mockup v12). */
@Component({
  selector: 'app-data-panel',
  imports: [TranslatePipe, ConfirmDialogComponent],
  templateUrl: './data-panel.component.html',
  styleUrl: './data-panel.component.scss',
})
export class DataPanelComponent implements OnInit {
  readonly settings = inject(SettingsModel);
  private readonly tauri = inject(TauriService);
  private readonly state = inject(AppState);

  get partList(): { id: Part; label: string }[] {
    return [
      { id: 'sessions', label: t('stats.sessions') },
      { id: 'settings', label: t('data.part-settings') },
      { id: 'memory', label: t('data.part-memory') },
    ];
  }
  /** Settings are off by default: importing them replaces this computer's (keys stay). */
  readonly parts = signal<ImportParts>({ sessions: true, settings: false, memory: true });
  readonly busy = signal(false);
  /** Result of the last export/import. */
  readonly note = signal<string | null>(null);
  readonly error = signal<string | null>(null);
  readonly info = signal<BackupInfo | null>(null);
  readonly backupLine = backupLine;
  readonly nextBackup = nextBackup;
  /** Unit of the "Co" field; whole days are shown as days. */
  readonly unit = signal<'hours' | 'days'>('days');

  async ngOnInit(): Promise<void> {
    const hours = this.settings.form()?.backupEveryHours ?? 24;
    this.unit.set(hours % 24 === 0 ? 'days' : 'hours');
    try {
      this.info.set(await this.tauri.backupInfo());
    } catch {
      // no backend — the line stays empty
    }
  }

  everyValue(hours: number): number {
    return this.unit() === 'days' ? hours / 24 : hours;
  }

  setEvery(n: number): void {
    this.settings.setBackupEveryHours(this.unit() === 'days' ? n * 24 : n);
  }

  /** The number stays, its meaning changes (3 days → 3 hours). */
  setUnit(unit: 'hours' | 'days'): void {
    const n = this.everyValue(this.settings.form()?.backupEveryHours ?? 24);
    this.unit.set(unit);
    this.setEvery(n);
  }

  async pickDir(): Promise<void> {
    const dir = await this.tauri.pickFolder().catch(() => null);
    if (dir) this.settings.setBackupDir(dir);
  }

  toggle(part: Part): void {
    this.parts.update((p) => ({ ...p, [part]: !p[part] }));
  }

  anyPart(): boolean {
    const p = this.parts();
    return p.sessions || p.settings || p.memory;
  }

  private async run(action: () => Promise<void>): Promise<void> {
    this.busy.set(true);
    this.error.set(null);
    try {
      await action();
    } catch (e) {
      this.error.set(String(e));
    } finally {
      this.busy.set(false);
    }
  }

  exportData(): Promise<void> {
    return this.run(async () => {
      const path = await this.tauri.exportData();
      if (path) this.note.set(t('mcp.exported', { path }));
    });
  }

  importData(): Promise<void> {
    return this.run(async () => {
      const report = await this.tauri.importData(this.parts());
      if (!report) return;
      this.note.set(importSummary(report));
      if (report.sessions) this.state.sessionsReload.update((n) => n + 1);
      if (report.settings) {
        this.state.setSettings(await this.tauri.getSettings());
        await this.settings.load();
      }
    });
  }

  backupNow(): Promise<void> {
    return this.run(async () => this.info.set(await this.tauri.backupNow()));
  }

  /** The copy the user picked, waiting for „Przywróć” (the dialog is open while set). */
  readonly copy = signal<CopyInfo | null>(null);

  restorePick(): Promise<void> {
    return this.run(async () => this.copy.set(await this.tauri.inspectBackupCopy(null)));
  }

  restoreMessage(c: CopyInfo): string {
    const when = c.writtenMs
      ? new Date(c.writtenMs).toLocaleString(currentLanguage(), {
          dateStyle: 'medium',
          timeStyle: 'short',
        })
      : '';
    return t('data.restore-message', {
      when,
      count: c.sessions,
      messages: c.messages,
    });
  }

  restore(c: CopyInfo): Promise<void> {
    this.copy.set(null);
    return this.run(async () => {
      if (!(await this.tauri.restoreBackupCopy(c.path))) this.note.set(t('data.restore-restart'));
    });
  }

  openFolder(): Promise<void> {
    return this.run(() => this.tauri.openBackupFolder());
  }
}
