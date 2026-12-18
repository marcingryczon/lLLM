import { computed, signal } from '@angular/core';
import { AgentToolPayload, AttachmentInfo, Message, ReplyStats } from '../../core/types';

/** A message created locally (echo / finished reply) before it is reloaded from the backend. */
function localMessage(
  role: string,
  content: string,
  cancelled = false,
  reasoning: string | null = null,
  reasoningMs: number | null = null,
  model: string | null = null,
  attachments: AttachmentInfo[] = [],
  stats: ReplyStats | null = null,
): Message {
  const now = Date.now();
  return {
    id: now,
    role,
    content,
    toolCalls: null,
    toolCallId: null,
    toolName: null,
    isError: 0,
    timestamp: now,
    cancelled,
    reasoning,
    reasoningMs,
    model,
    attachments,
    stats,
    checkpoint: null,
  };
}

/** One piece of the reply in flight, in the order it arrived: what the model thought and wrote
 *  before these tool calls (the last piece has no calls: what came after the last one). */
/** How much text and reasoning had arrived when a tool call came in. */
export interface ToolMark {
  live: number;
  reasoning: number;
}

export interface LiveSegment {
  reasoning: string;
  text: string;
  tools: AgentToolPayload[];
}

/**
 * Maszyna stanów czatu używana przez widok. Stan trzymany jest w sygnałach,
 * więc change detection bez zone.js automatycznie odmalowuje UI.
 * Publiczne API bez zmian: `messages/live/error/running` to sygnały
 * (odczyt jako sygnałów), te same metody co wcześniej.
 */
export class ChatModel {
  readonly _messages = signal<Message[]>([]);
  readonly _live = signal<string>('');
  readonly _error = signal<string | null>(null);
  readonly _running = signal<boolean>(false);
  readonly _liveReasoning = signal<string>('');
  readonly _liveTools = signal<AgentToolPayload[]>([]);
  readonly _notices = signal<string[]>([]);

  readonly messages = this._messages.asReadonly();
  readonly live = this._live.asReadonly();
  readonly error = this._error.asReadonly();
  readonly running = this._running.asReadonly();
  /** Reasoning of the reply in flight (shown in the live "Rozumowanie" block). */
  readonly liveReasoning = this._liveReasoning.asReadonly();
  /** Tool calls of the agent run in flight, in call order. */
  readonly liveTools = this._liveTools.asReadonly();
  /** Warnings about the agent run in flight (e.g. an MCP server that failed). */
  readonly notices = this._notices.asReadonly();
  /** Text and reasoning length when the last tool call finished (`null`: none finished yet). */
  private readonly toolMark = signal<{ live: number; reasoning: number } | null>(null);
  /** Text and reasoning length when each tool call first came in (cuts `liveSegments`). */
  private readonly toolAt = signal<Map<string, ToolMark>>(new Map());

  /**
   * The reply in flight in order: reasoning and text up to each group of tool calls, then the
   * calls, so the chat shows thinking → tools → thinking → tools instead of all the thinking
   * on top and every card below it.
   */
  readonly liveSegments = computed<LiveSegment[]>(() => {
    const reasoning = this._liveReasoning();
    const text = this._live();
    const at = this.toolAt();
    const segments: LiveSegment[] = [];
    let from = { live: 0, reasoning: 0 };
    for (const tool of this._liveTools()) {
      const mark = at.get(tool.callId) ?? from;
      const last = segments[segments.length - 1];
      if (last && mark.live === from.live && mark.reasoning === from.reasoning) {
        last.tools.push(tool);
        continue;
      }
      segments.push({
        reasoning: reasoning.slice(from.reasoning, mark.reasoning),
        text: text.slice(from.live, mark.live),
        tools: [tool],
      });
      from = mark;
    }
    const tail = {
      reasoning: reasoning.slice(from.reasoning),
      text: text.slice(from.live),
      tools: [],
    };
    if (tail.reasoning || tail.text || !segments.length) segments.push(tail);
    return segments.length === 1 && !reasoning && !text && !segments[0].tools.length
      ? []
      : segments;
  });

  /**
   * The agent's last finished tool call while the model has written nothing since (it reads the
   * result) — the chat shows "Model analizuje …" instead of silence.
   */
  readonly waitingTool = computed(() => {
    const mark = this.toolMark();
    const tools = this._liveTools();
    if (
      !mark ||
      !tools.length ||
      tools.some((t) => t.status === 'running' || t.status === 'pending')
    )
      return null;
    if (this._live().length !== mark.live || this._liveReasoning().length !== mark.reasoning)
      return null;
    return tools[tools.length - 1];
  });

  /** Agent progress ("krok n/8"), `null` outside agent runs. */
  readonly step = computed(() => {
    const tools = this._liveTools();
    if (tools.length === 0) return null;
    const last = tools[tools.length - 1];
    return { step: Math.max(...tools.map((t) => t.step)), maxSteps: last.maxSteps };
  });

  reset(): void {
    this.toolMark.set(null);
    this.toolAt.set(new Map());
    this._messages.set([]);
    this._live.set('');
    this._liveReasoning.set('');
    this._liveTools.set([]);
    this._notices.set([]);
    this._error.set(null);
    this._running.set(false);
  }

  setHistory(messages: Message[]): void {
    this.reset();
    this._messages.set([...messages]);
  }

  /** Dodaje lokalnie zachowaną (echo) wiadomość natychmiast. */
  push(role: string, content: string, attachments: AttachmentInfo[] = []): Message {
    const msg = localMessage(role, content, false, null, null, null, attachments);
    this._messages.update((ms) => [...ms, msg]);
    return msg;
  }

  /**
   * Shows again a reply still running that the view missed (the user was in another session):
   * text and reasoning streamed so far, with each tool card back where it came in (`at`, kept by
   * the chat while streaming). A card with no known place goes after what came before it.
   */
  replay(
    streamed: { text: string; reasoning: string },
    at: ReadonlyMap<string, ToolMark>,
    cards: AgentToolPayload[],
  ): void {
    const end = { live: streamed.text.length, reasoning: streamed.reasoning.length };
    let from = { live: 0, reasoning: 0 };
    const feed = (to: ToolMark) => {
      if (to.reasoning > from.reasoning)
        this.onReasoning(streamed.reasoning.slice(from.reasoning, to.reasoning));
      if (to.live > from.live) this.onDelta(streamed.text.slice(from.live, to.live));
      from = {
        live: Math.max(from.live, to.live),
        reasoning: Math.max(from.reasoning, to.reasoning),
      };
    };
    for (const card of cards) {
      const mark = at.get(card.callId) ?? end;
      feed({
        live: Math.min(mark.live, end.live),
        reasoning: Math.min(mark.reasoning, end.reasoning),
      });
      this.onAgentTool(card);
    }
    feed(end);
  }

  /** In-flight odpowiedź: kolejny fragment rozumowania modelu. */
  onReasoning(delta: string): void {
    if (!this._running()) this._running.set(true);
    this._liveReasoning.update((t) => t + delta);
  }

  onAgentNotice(message: string): void {
    this._notices.update((n) => [...n, message]);
  }

  /** Agent: tool call started or finished (updates the card with the same callId). */
  onAgentTool(p: AgentToolPayload): void {
    if (!this._running()) this._running.set(true);
    if (!this.toolAt().has(p.callId)) {
      const mark = { live: this._live().length, reasoning: this._liveReasoning().length };
      this.toolAt.update((m) => new Map(m).set(p.callId, mark));
    }
    this._liveTools.update((list) => {
      const i = list.findIndex((t) => t.callId === p.callId);
      return i < 0 ? [...list, p] : list.map((t, j) => (j === i ? p : t));
    });
    if (p.status === 'done' || p.status === 'error') {
      this.toolMark.set({ live: this._live().length, reasoning: this._liveReasoning().length });
    }
  }

  /** In-flight odpowiedź asystenta otrzymała kolejny fragment. */
  onDelta(delta: string): void {
    if (!this._running()) this._running.set(true);
    this._live.update((t) => t + delta);
  }

  /**
   * In-flight odpowiedź zakończona. `cancelled` = przerwana przez użytkownika:
   * częściowy tekst zostaje (oznaczony), pusty nie tworzy wiadomości.
   */
  onDone(
    fullText: string,
    cancelled = false,
    reasoning: string | null = null,
    reasoningMs: number | null = null,
    model: string | null = null,
    stats: ReplyStats | null = null,
    ids: { questionId?: number | null; messageId?: number | null } = {},
  ): void {
    // The local copies take the ids the database gave them, so actions on them (branch, edit)
    // find them there.
    const { questionId, messageId } = ids;
    if (questionId != null) {
      this._messages.update((ms) => {
        const at = ms.map((x) => x.role).lastIndexOf('user');
        return at < 0 ? ms : ms.map((x, i) => (i === at ? { ...x, id: questionId } : x));
      });
    }
    if (fullText || reasoning || !cancelled) {
      const reply = localMessage(
        'assistant',
        fullText,
        cancelled,
        reasoning,
        reasoningMs,
        model,
        [],
        stats,
      );
      if (messageId != null) reply.id = messageId;
      this._messages.update((ms) => [...ms, reply]);
    }
    this._live.set('');
    this._liveReasoning.set('');
    this._liveTools.set([]);
    this.toolMark.set(null);
    this.toolAt.set(new Map());
    this._notices.set([]);
    this._running.set(false);
    this._error.set(null);
  }

  onFail(message: string): void {
    this._error.set(message);
    this._running.set(false);
    this._liveReasoning.set('');
    this._liveTools.set([]);
    this.toolMark.set(null);
    this.toolAt.set(new Map());
    // Częściowy tekst trafia do historii, ale błąd pozostaje —
    // onDone() by go wyczyściło, więc dodajemy wiadomość bezpośrednio.
    const partial = this._live();
    if (partial) {
      this._messages.update((ms) => [...ms, localMessage('assistant', partial)]);
      this._live.set('');
    }
  }

  /** True podczas produkcji jakiejś odpowiedzi (streamowej albo agenta). */
  busy(): boolean {
    return this._running();
  }
}
