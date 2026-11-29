import { signal } from '@angular/core';
import { AppSettings, Message } from './types';

/**
 * Globalna, sygnalowa stan aplikacji (wymagane przez zoneless CD —
 * zwykła klasa po `await` nigdy się nie odmaluje).
 */
export class AppState {
  readonly sessionId = signal<string | null>(null);
  readonly model = signal<string>('');
  readonly messages = signal<Message[]>([]);
  readonly error = signal<string | null>(null);
  readonly settings = signal<AppSettings | undefined>(undefined);

  setSessionId(id: string | null): void {
    this.sessionId.set(id);
  }

  setModel(model: string): void {
    this.model.set(model);
  }

  /** Podmienia całą historię i czyści błąd (zanika przy zmianie sesji). */
  setMessages(messages: Message[]): void {
    this.messages.set([...messages]);
    this.error.set(null);
  }

  setError(message: string | null): void {
    this.error.set(message);
  }

  setSettings(settings: AppSettings): void {
    this.settings.set(settings);
  }
}