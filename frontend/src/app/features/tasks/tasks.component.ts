import { Component, computed, inject, OnDestroy, OnInit, signal } from '@angular/core';
import { AppState, folderName } from '../../core/app-state';
import { t } from '../../core/i18n/i18n';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { TauriService } from '../../core/tauri.service';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { dayName, runTime, scheduleLabel, TasksModel, WEEK } from './tasks.model';

/** Ustawienia → Zadania: what the app asks the model by itself, when, and with which rights. */
@Component({
  selector: 'app-tasks',
  imports: [TranslatePipe, ConfirmDialogComponent],
  providers: [TasksModel],
  templateUrl: './tasks.component.html',
  styleUrls: ['../memory/memory.component.scss', './tasks.component.scss'],
})
export class TasksComponent implements OnInit, OnDestroy {
  readonly tasks = inject(TasksModel);
  private readonly state = inject(AppState);
  private readonly tauri = inject(TauriService);

  readonly confirmDelete = signal(false);
  readonly week = WEEK;
  readonly dayName = dayName;
  readonly folderName = folderName;
  readonly schedule = scheduleLabel;
  readonly runTime = runTime;
  /** Saved connection profiles a task may run on (none saved = no choice). */
  readonly profiles = computed(() =>
    (this.state.settings()?.profiles ?? []).flatMap((p) =>
      p.id ? [{ id: p.id, name: p.name }] : [],
    ),
  );
  /** The task's profile was deleted since: its runs use the active connection. */
  readonly profileGone = computed(() => {
    const id = this.tasks.draft().profile;
    return !!id && !this.profiles().some((p) => p.id === id);
  });

  pickProfile(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.tasks.edit({ profile: value || null });
  }

  /** Closing the window ends the app, and the tasks with it. */
  readonly endsWithWindow = computed(() => {
    const s = this.state.settings();
    return !!s && !(s.tray && s.closeToTray);
  });

  private stop: (() => void) | undefined;
  private gone = false;

  async ngOnInit(): Promise<void> {
    void this.tasks.load();
    const stop = await this.tauri.onTasksChanged(() => void this.tasks.refresh());
    if (this.gone) stop();
    else this.stop = stop;
  }

  ngOnDestroy(): void {
    this.gone = true;
    this.stop?.();
  }

  text(event: Event): string {
    const field = event.target;
    return field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement
      ? field.value
      : '';
  }

  hours(event: Event): void {
    this.tasks.edit({ everyHours: Math.max(1, Math.trunc(Number(this.text(event))) || 1) });
  }

  async pickFolder(): Promise<void> {
    const folder = await this.tauri.pickFolder();
    if (folder) this.tasks.edit({ folder });
  }

  /** The chat of the last run, in the focused pane. */
  async openLast(id: string): Promise<void> {
    const session = (await this.tauri.listSessions()).find((s) => s.id === id);
    if (!session) {
      this.tasks.error.set(t('tasks.chat-gone'));
      return;
    }
    this.state.closeSettings();
    this.state.openSession(session);
  }

  remove(): void {
    this.confirmDelete.set(false);
    void this.tasks.remove();
  }
}
