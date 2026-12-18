import { signal } from '@angular/core';
import type { AppState } from '../../core/app-state';
import type { ToolMark } from './chat.model';

/** One reply in flight in a pane (see `RepliesModel`). */
export interface ReplyRun {
  /** Agent run: its stored transcript is reloaded when it ends. */
  agent: boolean;
  /** Stop requested, waiting for `chat/done`. */
  stopping: boolean;
  /** „Wyślij teraz” interrupted it: this queued message (its id) goes out right after it. */
  sendAfterStop: number | null;
  /** The model asked to write it („Porównaj” uses another one than the chat's). */
  model?: string | null;
  /**
   * The backend surely registered it: taken up from a closed pane, or its command already
   * returned. A Stop the backend no longer knows of then means it ended unheard.
   */
  known?: boolean;
}

/** Replies in flight in one pane and what each has streamed so far. */
export class RepliesModel {
  constructor(private readonly state: AppState) {}

  /**
   * Replies in flight in this pane, by session: several conversations may answer at once
   * (the backend runs each session on its own). The one on screen drives dots, Stop and the queue.
   */
  private readonly running = signal<ReadonlyMap<string, ReplyRun>>(new Map());
  /** Text and reasoning streamed so far per running session, with where each tool call came in
   *  (`at`) — replayed in that order when the user comes back. */
  readonly streamed = new Map<
    string,
    { text: string; reasoning: string; at: Map<string, ToolMark> }
  >();

  of(sessionId: string | null): ReplyRun | null {
    return (sessionId && this.running().get(sessionId)) || null;
  }

  begin(sessionId: string, agent: boolean, model: string | null = null): void {
    this.streamed.set(sessionId, { text: '', reasoning: '', at: new Map() });
    this.state.setReplying(sessionId, true);
    this.running.update((m) =>
      new Map(m).set(sessionId, { agent, stopping: false, sendAfterStop: null, model }),
    );
  }

  patch(sessionId: string, change: Partial<ReplyRun>): void {
    const run = this.running().get(sessionId);
    if (run) this.running.update((m) => new Map(m).set(sessionId, { ...run, ...change }));
  }

  /** The reply of `sessionId` ended; returns what it was (null: none ran). */
  finish(sessionId: string): ReplyRun | null {
    const run = this.running().get(sessionId) ?? null;
    this.streamed.delete(sessionId);
    this.state.setReplying(sessionId, false);
    if (run) {
      this.running.update((m) => {
        const next = new Map(m);
        next.delete(sessionId);
        return next;
      });
    }
    return run;
  }

  /** A reply of `sessionId` runs in this pane. */
  has(sessionId: string): boolean {
    return this.running().has(sessionId);
  }

  sessions(): string[] {
    return [...this.running().keys()];
  }
}
