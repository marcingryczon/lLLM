import { expect, test } from 'vitest';
import { SPEECH_RATE, toWav, wav } from './recorder';

const bytes = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

test('nagranie trafia do serwera jako WAV 16 kHz mono', async () => {
  const file = wav(new Float32Array([0, 1, -1, 2]), SPEECH_RATE);
  const view = new DataView(file.buffer);
  expect(new TextDecoder().decode(file.slice(0, 4))).toBe('RIFF');
  expect([view.getUint32(24, true), view.getUint16(22, true), view.getUint16(34, true)]).toEqual([
    16000, 1, 16,
  ]);
  expect([0, 2, 4, 6].map((i) => view.getInt16(44 + i, true))).toEqual([0, 32767, -32767, 32767]);

  // Half a second recorded at 48 kHz comes out as half a second at 16 kHz.
  const loud = new Blob([wav(new Float32Array(24_000).fill(0.5), 48_000) as BlobPart]);
  const sent = bytes(await toWav(loud));
  const samples = (sent.length - 44) / 2;
  expect(Math.abs(samples - 8_000)).toBeLessThan(20);
  expect(new DataView(sent.buffer).getInt16(44 + 8_000, true)).toBeGreaterThan(15_000);
});
