import type { AppState } from '../../core/app-state';
import { t } from '../../core/i18n/i18n';
import type { TauriService } from '../../core/tauri.service';
import type { SubtaskStatus } from '../../shared/ui/subtask-card/subtask-card.component';
import { isWorking, stoppedResult, subtaskArgs, subtaskChild, subtaskStatusLabel } from './subtask';

/** The `delegate_task` cards of a chat: what they show and their buttons. */
export class SubtasksModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
    private readonly fail: (message: string) => void,
  ) {}

  /** What a `delegate_task` card shows: A's tool status joined with session B's progress. */
  card(callId: string, args: string, toolStatus: string, output: string | null) {
    const a = subtaskArgs(args);
    const all = this.state.subtasks();
    const progress = Object.values(all).find((p) => p.callId === callId);
    let status: SubtaskStatus;
    if (isWorking(progress)) status = progress!.status as SubtaskStatus;
    else if (toolStatus === 'running') status = 'running';
    else if (toolStatus === 'error')
      status = progress?.status === 'cancelled' || stoppedResult(output) ? 'cancelled' : 'error';
    else status = 'done';
    const label =
      status === 'running' && !isWorking(progress)
        ? t('subtask.starting')
        : subtaskStatusLabel(isWorking(progress) ? progress : ({ status } as never));
    const child = subtaskChild(callId, this.state.sessionList(), all);
    return {
      ...a,
      status,
      label,
      tool: progress?.tool ?? null,
      output: output ?? '',
      canOpen: child !== null,
    };
  }

  /** Session B of a subtask card, opened beside this chat. */
  open(callId: string): void {
    const id = subtaskChild(callId, this.state.sessionList(), this.state.subtasks());
    if (!id) return;
    const known = this.state.sessionList().find((s) => s.id === id);
    const title = this.state.subtasks()[id]?.title ?? t('subtask.default-title');
    this.state.openBeside(known ?? { id, title, createdAt: 0, updatedAt: 0, projectDir: null });
  }

  /** "Zatrzymaj" on a subtask card: stops only session B (A gets "przerwane" and goes on). */
  stop(callId: string): void {
    const id = subtaskChild(callId, this.state.sessionList(), this.state.subtasks());
    if (id) void this.tauri.cancelChat(id).catch((e) => this.fail(String(e)));
  }
}
