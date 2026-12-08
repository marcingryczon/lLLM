import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { DatePipe } from '@angular/common';
import { AppState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { MemoryModel } from './memory.model';
import { TranslatePipe } from '../../core/i18n/translate.pipe';

/** "Pamięć": notes the model saved with `remember` (or added by hand), shared by all chats. */
@Component({
  selector: 'app-memory',
  imports: [TranslatePipe, DatePipe, ConfirmDialogComponent],
  providers: [MemoryModel],
  templateUrl: './memory.component.html',
  styleUrl: './memory.component.scss',
})
export class MemoryComponent implements OnInit {
  readonly memory = inject(MemoryModel);
  private readonly state = inject(AppState);
  private readonly tauri = inject(TauriService);
  readonly confirmDelete = signal(false);
  readonly enabled = computed(() => this.state.settings()?.memoryEnabled !== false);

  ngOnInit(): void {
    void this.memory.load();
  }

  async toggleEnabled(): Promise<void> {
    const on = !this.enabled();
    const before = this.state.settings();
    if (before) this.state.setSettings({ ...before, memoryEnabled: on });
    try {
      this.state.setSettings(await this.tauri.saveSettings({ memoryEnabled: on }));
    } catch (e) {
      if (before) this.state.setSettings(before);
      this.memory.error.set(String(e));
    }
  }

  openFolder(): void {
    this.tauri.openMemoryFolder().catch((e) => this.memory.error.set(String(e)));
  }

  async remove(): Promise<void> {
    this.confirmDelete.set(false);
    await this.memory.remove();
  }

  /** First line of an entry for the list. */
  preview(text: string): string {
    return (
      text
        .split('\n')
        .find((l) => l.trim())
        ?.replace(/^[-*#>\s]+/, '') ?? ''
    );
  }
}
