import { computed, inject, Injectable, signal } from '@angular/core';
import { currentLanguage, t } from '../../core/i18n/i18n';
import { TauriService } from '../../core/tauri.service';
import type { ScheduledTask } from '../../core/types';

/** 1 = Monday … 7 = Sunday, as the backend keeps them. */
export const WEEK = [1, 2, 3, 4, 5, 6, 7];

export const newTask = (): ScheduledTask => ({
  id: '',
  name: '',
  prompt: '',
  days: [1, 2, 3, 4, 5],
  time: '08:00',
  everyHours: 0,
  folder: null,
  readOnly: true,
  enabled: true,
  lastRunMs: null,
  lastSession: null,
  lastError: null,
  nextRunMs: null,
  running: false,
  profile: null,
});

/** Name of a weekday in the interface language ("pon.", "poniedziałek"). */
export function dayName(day: number, style: 'short' | 'long'): string {
  // 2024-01-01 was a Monday.
  return new Date(2024, 0, day).toLocaleDateString(currentLanguage(), { weekday: style });
}

/** "codziennie o 08:00", "pon., śr. o 08:00", "co 6 godzin" */
export function scheduleLabel(task: ScheduledTask): string {
  if (task.everyHours > 0) return t('tasks.every-label', { count: task.everyHours });
  const { time, days } = task;
  if (days.length === 7) return t('tasks.daily-at', { time });
  const names = [...days].sort((a, b) => a - b).map((d) => dayName(d, 'short'));
  return t('tasks.days-at', { days: names.join(', '), time });
}

/** "czw., 17 gru, 08:00" */
export function runTime(ms: number): string {
  return new Date(ms).toLocaleString(currentLanguage(), {
    weekday: 'short',
    day: 'numeric',
    month: 'short',
    hour: '2-digit',
    minute: '2-digit',
  });
}

/** "Zadania": questions the app asks by itself at set times, and the one being edited. */
@Injectable()
export class TasksModel {
  private readonly tauri = inject(TauriService);

  readonly tasks = signal<ScheduledTask[]>([]);
  readonly selectedId = signal<string | null>(null);
  readonly selected = computed(() => this.tasks().find((x) => x.id === this.selectedId()) ?? null);
  /** What the form shows (a copy until "Zapisz"). */
  readonly draft = signal<ScheduledTask>(newTask());
  readonly error = signal<string | null>(null);
  readonly saved = signal(false);

  async load(): Promise<void> {
    await this.run(async () => {
      await this.refresh();
      this.select(this.tasks()[0]?.id ?? null);
    });
  }

  /** Reads the tasks again (a run started or ended); what is being typed stays. */
  async refresh(): Promise<void> {
    this.tasks.set(await this.tauri.scheduledTasks());
  }

  select(id: string | null): void {
    this.selectedId.set(id);
    this.draft.set({ ...(this.selected() ?? newTask()) });
    this.error.set(null);
    this.saved.set(false);
  }

  edit(change: Partial<ScheduledTask>): void {
    this.draft.update((d) => ({ ...d, ...change }));
    this.saved.set(false);
  }

  toggleDay(day: number): void {
    const days = this.draft().days;
    this.edit({ days: days.includes(day) ? days.filter((d) => d !== day) : [...days, day] });
  }

  async save(): Promise<void> {
    await this.run(async () => {
      const id = await this.tauri.saveScheduledTask(this.draft());
      await this.refresh();
      this.select(id);
      this.saved.set(true);
    });
  }

  async remove(): Promise<void> {
    const id = this.selectedId();
    if (!id) return;
    await this.run(async () => {
      await this.tauri.deleteScheduledTask(id);
      await this.refresh();
      this.select(this.tasks()[0]?.id ?? null);
    });
  }

  async runNow(): Promise<void> {
    const id = this.selectedId();
    if (!id) return;
    await this.run(async () => {
      await this.tauri.runScheduledTask(id);
      await this.refresh();
    });
  }

  private async run(work: () => Promise<void>): Promise<void> {
    this.error.set(null);
    try {
      await work();
    } catch (e) {
      this.error.set(String(e));
    }
  }
}
