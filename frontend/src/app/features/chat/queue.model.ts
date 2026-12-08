import { signal } from '@angular/core';

/** A message typed while the model was answering. */
export interface QueuedMessage {
  id: number;
  text: string;
  /** Sent to the running agent (`steer_chat`); it joins the run at its next step. */
  steered: boolean;
}

/**
 * Messages waiting for the reply in progress to finish (Enter while the model works), and
 * messages handed to the running agent (Ctrl+Enter, steering) until it takes them.
 */
export class MessageQueue {
  private nextId = 1;
  readonly items = signal<QueuedMessage[]>([]);

  /** Adds `text` (trimmed; empty is ignored) and returns its id (0 when ignored). */
  add(text: string, steered = false): number {
    const t = text.trim();
    if (!t) return 0;
    const id = this.nextId++;
    this.items.update((list) => [...list, { id, text: t, steered }]);
    return id;
  }

  remove(id: number): void {
    this.items.update((list) => list.filter((i) => i.id !== id));
  }

  /** The agent did not accept it: it waits for the reply like a normal queued message. */
  unsteer(id: number): void {
    this.items.update((list) => list.map((i) => (i.id === id ? { ...i, steered: false } : i)));
  }

  /** The agent took the oldest `count` steered messages (`agent/steered`). */
  taken(count: number): void {
    let left = count;
    this.items.update((list) =>
      list.filter((i) => {
        if (i.steered && left > 0) {
          left--;
          return false;
        }
        return true;
      }),
    );
  }

  /** Everything still waiting as one message (sent after the reply), or null when empty. */
  drain(): string | null {
    const texts = this.items().map((i) => i.text);
    this.items.set([]);
    return texts.length ? texts.join('\n\n') : null;
  }
}
