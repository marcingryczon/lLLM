import type { Session, SubtaskPayload } from '../../core/types';
import { t } from '../../core/i18n/i18n';

/** The agent's tool that hands a task to a subtask session (`delegate.rs`, mockup `Czat v18`). */
export const SUBTASK_TOOL = 'delegate_task';
/** Mirrors `delegate::TITLE_CHARS`. */
const TITLE_CHARS = 60;

export interface SubtaskArgs {
  title: string;
  task: string;
  write: boolean;
}

/** Title, task and write flag of a `delegate_task` call (like `delegate::parse`). */
export function subtaskArgs(json: string): SubtaskArgs {
  let args: Record<string, unknown> = {};
  try {
    const v: unknown = JSON.parse(json);
    if (v && typeof v === 'object') args = v as Record<string, unknown>;
  } catch {
    // arguments still streaming or broken: a generic card
  }
  const task = typeof args['task'] === 'string' ? args['task'].trim() : '';
  const given = typeof args['title'] === 'string' ? args['title'].trim() : '';
  const raw = given || task.split('\n')[0] || t('subtask.default-title');
  const title =
    [...raw].length > TITLE_CHARS
      ? [...raw]
          .slice(0, TITLE_CHARS - 1)
          .join('')
          .trimEnd() + '…'
      : raw;
  const write =
    args['write'] === true ||
    (typeof args['write'] === 'string' && args['write'].toLowerCase() === 'true');
  return { title, task, write };
}

/** The badge of a subtask card; no progress known = a finished subtask from the history. */
export function subtaskStatusLabel(p: SubtaskPayload | undefined): string {
  switch (p?.status) {
    case 'running':
      return p.step > 0
        ? t('subtask.step', { step: p.step }) + (p.tool ? ' · ' + p.tool : '')
        : t('subtask.starting');
    case 'pending':
      return t('subtask.pending');
    case 'cancelled':
      return t('subtask.cancelled');
    case 'error':
      return t('subtask.error');
    default:
      return t('subtask.done');
  }
}

/** The subtask session of the call `callId`: from the sessions list, else from live progress. */
export function subtaskChild(
  callId: string,
  sessions: readonly Session[],
  progress: Readonly<Record<string, SubtaskPayload>>,
): string | null {
  return (
    sessions.find((s) => s.parentCallId === callId)?.id ??
    Object.values(progress).find((p) => p.callId === callId)?.childId ??
    null
  );
}

/** A subtask still working (its pane follows it live). */
export function isWorking(p: SubtaskPayload | undefined): boolean {
  return p?.status === 'running' || p?.status === 'pending';
}

/** Mirrors `delegate::CANCELLED_MARK`: the result of a subtask the user stopped starts with it. */
const CANCELLED_MARK = '⏹';

/** The `delegate_task` result says the user stopped the subtask (the same in every language). */
export function stoppedResult(output: string | null | undefined): boolean {
  return (output ?? '').trimStart().startsWith(CANCELLED_MARK);
}
