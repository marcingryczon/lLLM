import { computed, signal } from '@angular/core';
import type { AttachmentCheck, AttachmentInput } from '../../core/types';
import { fmt, t } from '../../core/i18n/i18n';

/** Files in one message (keeps requests and the model's context reasonable). */
export const MAX_ATTACHMENTS = 10;
/**
 * Largest file read at all — the same as `attachments::MAX_FILE_BYTES` in the backend
 * (`scripts/limits.test.mjs` compares them): a bigger one is refused before it is read into
 * the window's memory.
 */
export const MAX_FILE_BYTES = 50 * 1024 * 1024;
/** Files read and checked at the same time; the others wait (memory of the window, CPU). */
export const MAX_READING = 2;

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
  return `${fmt(bytes / 1024 / 1024, 1)} MB`;
}

/** "1 znak", "4 znaki", "5 znaków", "12 345 znaków". */
export function charsLabel(n: number): string {
  return t('attachment.chars', { count: n, n: fmt(n) });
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

  /** The conversation whose composer these files belong to (its draft key). */
  owner = '';
  /**
   * A file still being read or checked when the composer moved to another conversation: the
   * change goes to that conversation's saved draft instead of the composer on screen.
   */
  elsewhere:
    ((owner: string, change: (files: PendingAttachment[]) => PendingAttachment[]) => void) | null =
    null;

  constructor(private readonly inspect: (input: AttachmentInput) => Promise<AttachmentCheck>) {}

  private reading = 0;
  private readonly turns: (() => void)[] = [];

  /** Waits for one of the `MAX_READING` places. */
  private async turn(): Promise<void> {
    if (this.reading < MAX_READING) {
      this.reading++;
      return;
    }
    await new Promise<void>((go) => this.turns.push(go));
  }

  private done(): void {
    const next = this.turns.shift();
    if (next) next();
    else this.reading--;
  }

  /** Applies `change` to the files of `owner`: the composer, or that conversation's draft. */
  private put(owner: string, change: (files: PendingAttachment[]) => PendingAttachment[]): void {
    if (owner === this.owner) this._items.update(change);
    else this.elsewhere?.(owner, change);
  }

  async add(files: Iterable<File>): Promise<void> {
    const room = MAX_ATTACHMENTS - this._items().length;
    const list = [...files];
    if (list.length > room) {
      this._notice.set(t('attachment.too-many', { max: MAX_ATTACHMENTS }));
    }
    await Promise.all(list.slice(0, Math.max(room, 0)).map((f) => this.addOne(f)));
  }

  private async addOne(file: File): Promise<void> {
    const id = this.nextId++;
    const owner = this.owner;
    const tooBig = file.size > MAX_FILE_BYTES;
    this.put(owner, (list) => [
      ...list,
      {
        id,
        name: file.name,
        size: file.size,
        input: { name: file.name, mime: file.type, dataBase64: '' },
        preview: null,
        status: tooBig ? 'error' : 'checking',
        check: null,
        error: tooBig
          ? t('attachment.too-big', {
              name: file.name,
              size: sizeLabel(file.size),
              max: MAX_FILE_BYTES / 1024 / 1024,
            })
          : null,
      },
    ]);
    if (tooBig) return;
    await this.turn();
    try {
      // Taken away while waiting for its turn: nothing to read.
      if (owner === this.owner && !this._items().some((a) => a.id === id)) return;
      const dataBase64 = bytesToBase64(new Uint8Array(await file.arrayBuffer()));
      const input: AttachmentInput = { name: file.name, mime: file.type, dataBase64 };
      const preview = file.type.startsWith('image/')
        ? `data:${file.type};base64,${dataBase64}`
        : null;
      this.patch(owner, id, { input, preview });
      const check = await this.inspect(input);
      this.patch(owner, id, { status: 'ok', check });
    } catch (e) {
      this.patch(owner, id, { status: 'error', error: String(e) });
    } finally {
      this.done();
    }
  }

  private patch(owner: string, id: number, change: Partial<PendingAttachment>): void {
    this.put(owner, (list) => list.map((a) => (a.id === id ? { ...a, ...change } : a)));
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
    // Ids stay (a check still running finds its file); only a clash gets a new one.
    const taken = new Set(this._items().map((a) => a.id));
    const back = files
      .slice(0, room)
      .map((a) => (taken.has(a.id) ? { ...a, id: this.nextId++ } : a));
    this._items.update((list) => [...list, ...back]);
  }

  /** Payload for `ChatRequest.attachments`. */
  inputs(): AttachmentInput[] {
    return this._items()
      .filter((a) => a.status === 'ok')
      .map((a) => a.input);
  }
}
