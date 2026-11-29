import { signal } from '@angular/core';
import { Message } from '../../core/types';

/** A message created locally (echo / finished reply) before it is reloaded from the backend. */
function localMessage(
  role: string,
  content: string,
  cancelled = false,
  reasoning: string | null = null,
  reasoningMs: number | null = null,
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
  };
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

  readonly messages = this._messages.asReadonly();
  readonly live = this._live.asReadonly();
  readonly error = this._error.asReadonly();
  readonly running = this._running.asReadonly();
  /** Reasoning of the reply in flight (shown in the live "Rozumowanie" block). */
  readonly liveReasoning = this._liveReasoning.asReadonly();

  reset(): void {
    this._messages.set([]);
    this._live.set('');
    this._liveReasoning.set('');
    this._error.set(null);
    this._running.set(false);
  }

  setHistory(messages: Message[]): void {
    this.reset();
    this._messages.set([...messages]);
  }

  /** Dodaje lokalnie zachowaną (echo) wiadomość natychmiast. */
  push(role: string, content: string): Message {
    const msg = localMessage(role, content);
    this._messages.update(ms => [...ms, msg]);
    return msg;
  }

  /** In-flight odpowiedź: kolejny fragment rozumowania modelu. */
  onReasoning(delta: string): void {
    if (!this._running()) this._running.set(true);
    this._liveReasoning.update(t => t + delta);
  }

  /** In-flight odpowiedź asystenta otrzymała kolejny fragment. */
  onDelta(delta: string): void {
    if (!this._running()) this._running.set(true);
    this._live.update(t => t + delta);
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
  ): void {
    if (fullText || reasoning || !cancelled) {
      this._messages.update(ms => [
        ...ms,
        localMessage('assistant', fullText, cancelled, reasoning, reasoningMs),
      ]);
    }
    this._live.set('');
    this._liveReasoning.set('');
    this._running.set(false);
    this._error.set(null);
  }

  onFail(message: string): void {
    this._error.set(message);
    this._running.set(false);
    this._liveReasoning.set('');
    // Częściowy tekst trafia do historii, ale błąd pozostaje —
    // onDone() by go wyczyściło, więc dodajemy wiadomość bezpośrednio.
    const partial = this._live();
    if (partial) {
      this._messages.update(ms => [...ms, localMessage('assistant', partial)]);
      this._live.set('');
    }
  }

  /** True podczas produkcji jakiejś odpowiedzi (streamowej albo agenta). */
  busy(): boolean {
    return this._running();
  }
}
