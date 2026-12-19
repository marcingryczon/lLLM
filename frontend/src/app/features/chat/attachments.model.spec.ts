import { describe, expect, it, vi } from 'vitest';
import {
  AttachmentsModel,
  MAX_FILE_BYTES,
  MAX_READING,
  bytesToBase64,
  sizeLabel,
} from './attachments.model';
import type { AttachmentCheck, AttachmentInput } from '../../core/types';

function file(name: string, body: string | Uint8Array, type = ''): File {
  return new File([body as BlobPart], name, { type });
}

/** Inspect stub: text for .txt, image for .png, error otherwise; resolved on demand. */
function inspector() {
  const seen: AttachmentInput[] = [];
  const inspect = (input: AttachmentInput): Promise<AttachmentCheck> => {
    seen.push(input);
    if (input.name.endsWith('.txt'))
      return Promise.resolve({ kind: 'text', chars: 5, truncated: false });
    if (input.name.endsWith('.png'))
      return Promise.resolve({ kind: 'image', chars: 0, truncated: false });
    return Promise.reject('stary.doc: nieobsługiwany format (.doc)');
  };
  return { inspect, seen };
}

describe('AttachmentsModel', () => {
  it('encodes bytes as base64 (also large buffers)', () => {
    expect(bytesToBase64(new TextEncoder().encode('zażółć'))).toBe('emHFvMOzxYLEhw==');
    const big = new Uint8Array(200_000).fill(65);
    expect(bytesToBase64(big)).toBe(btoa('A'.repeat(200_000)));
  });

  it('refuses a file over the limit before reading it', async () => {
    const { inspect, seen } = inspector();
    const m = new AttachmentsModel(inspect);
    const read = vi.fn(async () => new ArrayBuffer(0));
    const huge = {
      name: 'film.mp4',
      size: MAX_FILE_BYTES + 1,
      type: 'video/mp4',
      arrayBuffer: read,
    };
    await m.add([huge as unknown as File]);
    expect(read).not.toHaveBeenCalled();
    expect(seen).toEqual([]);
    const [chip] = m.items();
    expect(chip.status).toBe('error');
    expect(chip.error).toBe('film.mp4: plik ma 50,0 MB, a limit to 50 MB.');
    expect(m.inputs()).toEqual([]);
  });

  it(`reads and checks at most ${MAX_READING} files at once; the others wait their turn`, async () => {
    let running = 0;
    let most = 0;
    const done: (() => void)[] = [];
    const inspect = () =>
      new Promise<AttachmentCheck>((resolve) => {
        running++;
        most = Math.max(most, running);
        done.push(() => {
          running--;
          resolve({ kind: 'text', chars: 1, truncated: false });
        });
      });
    const m = new AttachmentsModel(inspect);
    const adding = m.add(['a', 'b', 'c', 'd', 'e'].map((n) => file(`${n}.txt`, n, 'text/plain')));
    await vi.waitFor(() => expect(running).toBe(MAX_READING));
    expect(
      m.items().map((a) => a.name),
      'every chip shows at once',
    ).toEqual(['a.txt', 'b.txt', 'c.txt', 'd.txt', 'e.txt']);
    expect(m.ready()).toBe(false);
    for (let i = 0; i < 5; i++) {
      await vi.waitFor(() => expect(done.length).toBeGreaterThan(0));
      expect(running).toBeLessThanOrEqual(MAX_READING);
      done.shift()!();
    }
    await adding;
    expect(most).toBe(MAX_READING);
    expect(m.items().every((a) => a.status === 'ok')).toBe(true);
    expect(m.inputs().map((i) => i.dataBase64)).toEqual(['YQ==', 'Yg==', 'Yw==', 'ZA==', 'ZQ==']);
  });

  it('formats sizes in Polish units', () => {
    expect(sizeLabel(512)).toBe('512 B');
    expect(sizeLabel(2048)).toBe('2 KB');
    expect(sizeLabel(5 * 1024 * 1024)).toBe('5,0 MB');
  });

  it('reads and checks every added file; the checked ones become request inputs', async () => {
    const { inspect, seen } = inspector();
    const m = new AttachmentsModel(inspect);
    await m.add([file('notatki.txt', 'hello', 'text/plain'), file('stary.doc', 'x')]);

    expect(seen[0]).toEqual({ name: 'notatki.txt', mime: 'text/plain', dataBase64: btoa('hello') });
    const [ok, bad] = m.items();
    expect(ok.status).toBe('ok');
    expect(ok.check?.chars).toBe(5);
    expect(bad.status).toBe('error');
    expect(bad.error).toContain('nieobsługiwany format');
    expect(m.ready()).toBe(false);

    m.remove(bad.id);
    expect(m.ready()).toBe(true);
    expect(m.inputs().map((i) => i.name)).toEqual(['notatki.txt']);
  });

  it('images get a local preview for the composer', async () => {
    const m = new AttachmentsModel(inspector().inspect);
    await m.add([file('foto.png', new Uint8Array([0x89, 0x50, 0x4e, 0x47]), 'image/png')]);
    expect(m.items()[0].preview).toMatch(/^data:image\/png;base64,/);
  });

  it('is not ready while a file is still being checked', async () => {
    let release!: (c: AttachmentCheck) => void;
    const m = new AttachmentsModel(() => new Promise((r) => (release = r)));
    const adding = m.add([file('a.txt', 'a')]);
    await vi.waitFor(() => expect(release).toBeDefined());
    expect(m.items()[0]?.status).toBe('checking');
    expect(m.ready()).toBe(false);
    release({ kind: 'text', chars: 1, truncated: false });
    await adding;
    expect(m.ready()).toBe(true);
  });

  it('caps the number of files and clears after sending', async () => {
    const m = new AttachmentsModel(inspector().inspect);
    const many = Array.from({ length: 12 }, (_, i) => file(`f${i}.txt`, 'x'));
    await m.add(many);
    expect(m.items().length).toBe(10);
    expect(m.notice()).toContain('10');
    m.clear();
    expect(m.items()).toEqual([]);
    expect(m.notice()).toBeNull();
  });
});

describe('restore', () => {
  it('oddaje pliki z kolejki do kompozytora (nowe id, bez przekroczenia limitu)', async () => {
    const m = new AttachmentsModel(() =>
      Promise.resolve({ kind: 'text', chars: 1, truncated: false }),
    );
    await m.add([new File(['a'], 'jest.md')]);
    const back = {
      id: 1,
      name: 'z-kolejki.png',
      size: 4,
      input: { name: 'z-kolejki.png', mime: 'image/png', dataBase64: 'AAAA' },
      preview: null,
      status: 'ok' as const,
      check: null,
      error: null,
    };
    m.restore([back]);
    expect(m.items().map((a) => a.name)).toEqual(['jest.md', 'z-kolejki.png']);
    expect(new Set(m.items().map((a) => a.id)).size).toBe(2);
    m.restore(Array.from({ length: 12 }, () => back));
    expect(m.items().length).toBe(10);
  });
});

describe('AttachmentsModel — rozmowa zmieniona w trakcie odczytu pliku', () => {
  it('plik czytany, gdy użytkownik przeszedł do innej rozmowy, trafia do szkicu swojej rozmowy', async () => {
    const { inspect } = inspector();
    const m = new AttachmentsModel(inspect);
    const parked = new Map<string, import('./attachments.model').PendingAttachment[]>();
    m.elsewhere = (owner, change) => parked.set(owner, change(parked.get(owner) ?? []));
    m.owner = 's1';
    let read: ((b: ArrayBuffer) => void) | null = null;
    const slow = Object.assign(file('notatki.txt', 'x'), {
      arrayBuffer: () => new Promise<ArrayBuffer>((r) => (read = r)),
    });
    const adding = m.add([slow]);
    // The user switches to another chat while the file is read: the composer keeps its chips
    // in that chat's draft (ChatComponent.swapDraft).
    parked.set('s1', m.items());
    m.owner = 's2';
    m.clear();
    await vi.waitFor(() => expect(read).not.toBeNull());
    read!(new TextEncoder().encode('treść').buffer as ArrayBuffer);
    await adding;
    expect(m.items()).toEqual([]);
    expect(parked.get('s1')?.map((a) => [a.name, a.status])).toEqual([['notatki.txt', 'ok']]);
  });

  it('pliki wracające ze szkicu zachowują swoje id (sprawdzenie, które jeszcze trwa, je znajdzie)', async () => {
    const { inspect } = inspector();
    const m = new AttachmentsModel(inspect);
    await m.add([file('a.txt', 'a')]);
    const saved = m.items();
    m.clear();
    m.restore(saved);
    expect(m.items().map((a) => a.id)).toEqual(saved.map((a) => a.id));
  });
});
