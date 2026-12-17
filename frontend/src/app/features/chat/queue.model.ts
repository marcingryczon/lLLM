import { signal } from '@angular/core';
import type { PendingAttachment } from './attachments.model';

/** A message typed while the model was answering. */
export interface QueuedMessage {
  id: number;
  /** The conversation it waits in (several may answer at once). */
  sessionId: string;
  text: string;
  /** Sent to the running agent (`steer_chat`); it joins the run at its next step. */
  steered: boolean;
  /** Files attached in the composer when it was queued (they go out with it). */
  files: PendingAttachment[];
}

/** What the queue sends after the reply. */
export interface DrainedQueue {
  text: string;
  files: PendingAttachment[];
}

/**
 * Messages waiting for the reply in progress to finish (Enter while the model works), and
 * messages handed to the running agent („Przekaż agentowi”, steering) until it takes them — per conversation.
 */
export class MessageQueue {
  private nextId = 1;
  readonly items = signal<QueuedMessage[]>([]);

  /** The messages waiting in one conversation, in order. */
  of(sessionId: string | null): QueuedMessage[] {
    return this.items().filter((i) => i.sessionId === sessionId);
  }

  /** Adds `text` (trimmed) with its files; nothing to send is ignored. Returns its id (0 when ignored). */
  add(sessionId: string, text: string, steered = false, files: PendingAttachment[] = []): number {
    const t = text.trim();
    if (!t && !files.length) return 0;
    const id = this.nextId++;
    this.items.update((list) => [...list, { id, sessionId, text: t, steered, files }]);
    return id;
  }

  remove(id: number): void {
    this.items.update((list) => list.filter((i) => i.id !== id));
  }

  /** A waiting message is handed to the running agent (the button „Przekaż agentowi”). */
  steer(id: number): void {
    this.items.update((list) => list.map((i) => (i.id === id ? { ...i, steered: true } : i)));
  }

  /** The agent did not accept it: it waits for the reply like a normal queued message. */
  unsteer(id: number): void {
    this.items.update((list) => list.map((i) => (i.id === id ? { ...i, steered: false } : i)));
  }

  /** The agent of `sessionId` took its oldest `count` steered messages (`agent/steered`). */
  taken(sessionId: string, count: number): void {
    let left = count;
    this.items.update((list) =>
      list.filter((i) => {
        if (i.sessionId === sessionId && i.steered && left > 0) {
          left--;
          return false;
        }
        return true;
      }),
    );
  }

  /**
   * Takes the one message to send now (the reply was interrupted for it), or null when it is gone.
   * What was handed to the interrupted agent and not taken waits like the rest.
   */
  take(sessionId: string, id: number): DrainedQueue | null {
    const one = this.of(sessionId).find((i) => i.id === id);
    if (!one) return null;
    this.items.update((list) =>
      list
        .filter((i) => i.id !== id)
        .map((i) => (i.sessionId === sessionId && i.steered ? { ...i, steered: false } : i)),
    );
    return { text: one.text, files: one.files };
  }

  /** Everything still waiting in `sessionId` as one message (sent after its reply), or null. */
  drain(sessionId: string): DrainedQueue | null {
    const mine = this.of(sessionId);
    if (!mine.length) return null;
    this.items.update((list) => list.filter((i) => i.sessionId !== sessionId));
    return {
      text: mine
        .map((i) => i.text)
        .filter(Boolean)
        .join('\n\n'),
      files: mine.flatMap((i) => i.files),
    };
  }
}
