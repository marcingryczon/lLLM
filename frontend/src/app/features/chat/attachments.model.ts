import { computed, signal } from '@angular/core';
import type { AttachmentCheck, AttachmentInput } from '../../core/types';

/** Files in one message (keeps requests and the model's context reasonable). */
export const MAX_ATTACHMENTS = 10;

export interface PendingAttachment {
  id: number;
  name: string;
  size: number;
  input: AttachmentInput;
  /** `data:` URL for images (composer thumbnail). */
  preview: string | null;
  status: 'checking' | 'ok' | 'error';
  check: AttachmentCheck | null;
  error: string | null;
}

/** Base64 without blowing the call stack on large files. */
export function bytesToBase64(bytes: Uint8Array): string {
  let binary = '';
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

export function sizeLabel(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1).replace('.', ',')} MB`;
}

/** "1 znak", "4 znaki", "5 znaków", "12 345 znaków". */
export function charsLabel(n: number): string {
  const num = n.toLocaleString('pl-PL');
  if (n === 1) return `${num} znak`;
  const last = n % 10;
  const lastTwo = n % 100;
  const few = last >= 2 && last <= 4 && (lastTwo < 12 || lastTwo > 14);
  return `${num} ${few ? 'znaki' : 'znaków'}`;
}

/** Files picked in the composer: read, checked by the backend, sent with the next message. */
export class AttachmentsModel {
  private nextId = 1;
  private readonly _items = signal<PendingAttachment[]>([]);
  private readonly _notice = signal<string | null>(null);

  readonly items = this._items.asReadonly();
  /** E.g. "too many files" (shown under the chips). */
  readonly notice = this._notice.asReadonly();
  /** Every file checked and usable — the message may be sent. */
  readonly ready = computed(() => this._items().every((a) => a.status === 'ok'));

  constructor(private readonly inspect: (input: AttachmentInput) => Promise<AttachmentCheck>) {}

  async add(files: Iterable<File>): Promise<void> {
    const room = MAX_ATTACHMENTS - this._items().length;
    const list = [...files];
    if (list.length > room) {
      this._notice.set(`Można dołączyć najwyżej ${MAX_ATTACHMENTS} plików do jednej wiadomości.`);
    }
    await Promise.all(list.slice(0, Math.max(room, 0)).map((f) => this.addOne(f)));
  }

  private async addOne(file: File): Promise<void> {
    const id = this.nextId++;
    const dataBase64 = bytesToBase64(new Uint8Array(await file.arrayBuffer()));
    const input: AttachmentInput = { name: file.name, mime: file.type, dataBase64 };
    const preview = file.type.startsWith('image/')
      ? `data:${file.type};base64,${dataBase64}`
      : null;
    this._items.update((list) => [
      ...list,
      {
        id,
        name: file.name,
        size: file.size,
        input,
        preview,
        status: 'checking',
        check: null,
        error: null,
      },
    ]);
    try {
      const check = await this.inspect(input);
      this.patch(id, { status: 'ok', check });
    } catch (e) {
      this.patch(id, { status: 'error', error: String(e) });
    }
  }

  private patch(id: number, change: Partial<PendingAttachment>): void {
    this._items.update((list) => list.map((a) => (a.id === id ? { ...a, ...change } : a)));
  }

  remove(id: number): void {
    this._items.update((list) => list.filter((a) => a.id !== id));
    this._notice.set(null);
  }

  clear(): void {
    this._items.set([]);
    this._notice.set(null);
  }

  /** Files of a queued message that was not sent (Stop) come back to the composer. */
  restore(files: PendingAttachment[]): void {
    const room = Math.max(MAX_ATTACHMENTS - this._items().length, 0);
    const back = files.slice(0, room).map((a) => ({ ...a, id: this.nextId++ }));
    this._items.update((list) => [...list, ...back]);
  }

  /** Payload for `ChatRequest.attachments`. */
  inputs(): AttachmentInput[] {
    return this._items()
      .filter((a) => a.status === 'ok')
      .map((a) => a.input);
  }
}
