import { signal } from '@angular/core';
import type { TauriService } from './tauri.service';
import type { ModelCapabilities, ModelCheck, ModelEfforts } from './types';

/**
 * What a model can do, as the backend describes it (`capability::describe`: the user's lists,
 * what the server refused, the family rule, the default). The UI keeps no rules of its own: it
 * asks once per model, chat and lists, and shows nothing until the answer is there.
 */
export class Capabilities {
  private readonly known = signal(new Map<string, ModelCapabilities | null>());
  private readonly asked = new Set<string>();

  constructor(private readonly tauri: TauriService) {}

  /**
   * The description of `model` (`null` while it is asked or when the bridge failed). `sessionId` =
   * on that chat's connection; `lists` = "Myślenie" lists being edited (unsaved); `checks` = the
   * saved verdicts of the model check (only for the key: a change asks again).
   */
  of(
    model: string,
    opts: { sessionId?: string; lists?: ModelEfforts[]; checks?: ModelCheck[] } = {},
  ): ModelCapabilities | null {
    const key = JSON.stringify([
      model,
      opts.sessionId ?? null,
      opts.lists ?? null,
      opts.checks ?? null,
    ]);
    const found = this.known().get(key);
    if (found !== undefined) return found;
    if (!this.asked.has(key)) {
      this.asked.add(key);
      // Not inside the read: a signal may be read in a computed, but not written there.
      queueMicrotask(() => void this.load(key, model, opts));
    }
    return null;
  }

  private async load(
    key: string,
    model: string,
    opts: { sessionId?: string; lists?: ModelEfforts[] },
  ): Promise<void> {
    let answer: ModelCapabilities | null = null;
    try {
      answer = await this.tauri.modelCapabilities(model, opts.sessionId, opts.lists);
    } catch {
      answer = null; // shown as "nothing to pick"; not asked again in a loop
    }
    this.known.update((m) => new Map(m).set(key, answer));
  }
}
