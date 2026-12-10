import type { AgentToolPayload, Message } from '../../core/types';

/** The agent's plan tool (`plan.rs`). */
export const PLAN_TOOL = 'update_plan';

export type PlanStatus = 'pending' | 'in_progress' | 'done';

export interface PlanItem {
  text: string;
  status: PlanStatus;
}

function status(raw: unknown): PlanStatus {
  const s = String(raw ?? '')
    .trim()
    .toLowerCase()
    .replace(/[- ]/g, '_');
  if (['done', 'completed', 'complete', 'finished'].includes(s)) return 'done';
  if (['in_progress', 'active', 'doing', 'current', 'running'].includes(s)) return 'in_progress';
  return 'pending';
}

/** Steps from `update_plan` arguments — the same tolerance as `plan::parse`; null when invalid. */
export function parsePlan(args: string): PlanItem[] | null {
  let v: Record<string, unknown>;
  try {
    v = JSON.parse(args) as Record<string, unknown>;
  } catch {
    return null;
  }
  const list = ['items', 'steps', 'plan', 'todos', 'todo', 'tasks', 'list']
    .map((k) => v?.[k])
    .find(Array.isArray) as unknown[] | undefined;
  if (!list?.length || list.length > 30) return null;
  const items: PlanItem[] = [];
  for (const item of list) {
    const o = (typeof item === 'object' && item !== null ? item : {}) as Record<string, unknown>;
    const raw =
      typeof item === 'string'
        ? item
        : ['text', 'step', 'title', 'content', 'task', 'description', 'name', 'label']
            .map((k) => o[k])
            .find((t) => typeof t === 'string');
    const text = String(raw ?? '').trim();
    if (!text) return null;
    items.push({ text, status: status(o['status']) });
  }
  return items;
}

/**
 * The plan of the current task: the latest valid `update_plan` since the user's last message,
 * the stored history first, then the calls of the reply in flight.
 */
export function currentPlan(messages: Message[], live: AgentToolPayload[]): PlanItem[] | null {
  let plan: PlanItem[] | null = null;
  const failed = new Set(
    messages.filter((m) => m.role === 'tool' && m.isError).map((m) => m.toolCallId),
  );
  for (const m of messages) {
    if (m.role === 'user') plan = null;
    if (m.role !== 'assistant' || !m.toolCalls) continue;
    try {
      for (const c of JSON.parse(m.toolCalls) as {
        id?: string;
        function?: { name?: string; arguments?: string };
      }[]) {
        if (c.function?.name !== PLAN_TOOL || failed.has(c.id ?? '')) continue;
        plan = parsePlan(c.function.arguments ?? '') ?? plan;
      }
    } catch {
      // malformed tool_calls JSON: no plan from this turn
    }
  }
  for (const t of live) {
    if (t.name === PLAN_TOOL && t.status === 'done') plan = parsePlan(t.arguments) ?? plan;
  }
  return plan;
}
