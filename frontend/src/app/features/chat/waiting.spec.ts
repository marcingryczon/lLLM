import { expect, test } from 'vitest';
import { waitingLabel } from './waiting';
import type { AgentToolPayload, AttachmentInfo } from '../../core/types';

const file = (name: string, chars: number, kind = 'text'): AttachmentInfo => ({
  id: 1,
  name,
  mime: '',
  kind,
  size: chars,
  chars,
  truncated: false,
});
const tool = (name: string, args: object, output = '', status = 'done'): AgentToolPayload => ({
  sessionId: 's',
  callId: 'c',
  name,
  arguments: JSON.stringify(args),
  status,
  reason: null,
  output,
  durationMs: 5,
  step: 1,
  maxSteps: 0,
  preview: null,
});

test('jeden załączony plik: nazwa, przybliżona liczba znaków i sekundy', () => {
  expect(
    waitingLabel({
      attachments: [file('umowa.pdf', 52_340)],
      lastTool: null,
      seconds: 14,
      historyTokens: null,
    }),
  ).toBe('Model czyta plik „umowa.pdf” (≈52,3 tys. znaków) · 14 s');
});

test('kilka plików i obrazy', () => {
  const files = [file('a.txt', 1200), file('b.md', 800), file('c.csv', 3000)];
  expect(
    waitingLabel({ attachments: files, lastTool: null, seconds: 3, historyTokens: null }),
  ).toBe('Model czyta 3 pliki (≈5000 znaków) · 3 s');
  expect(
    waitingLabel({
      attachments: [file('x.png', 0, 'image')],
      lastTool: null,
      seconds: 0,
      historyTokens: null,
    }),
  ).toBe('Model ogląda obraz „x.png”');
  const mixed = [file('x.png', 0, 'image'), file('y.png', 0, 'image')];
  expect(
    waitingLabel({ attachments: mixed, lastTool: null, seconds: 2, historyTokens: null }),
  ).toBe('Model ogląda 2 obrazy · 2 s');
});

test('bez plików: pytanie, z długą historią — ile tokenów rozmowy', () => {
  expect(waitingLabel({ attachments: [], lastTool: null, seconds: 0, historyTokens: null })).toBe(
    'Model przetwarza pytanie',
  );
  expect(waitingLabel({ attachments: [], lastTool: null, seconds: 6, historyTokens: 48_000 })).toBe(
    'Model przetwarza pytanie i 48k tokenów rozmowy · 6 s',
  );
});

test('agent po narzędziu: plik z read_file po nazwie, inne narzędzia po nazwie narzędzia', () => {
  const read = tool('read_file', { path: 'D:\\repo\\src\\main.rs' }, 'x'.repeat(12_000));
  expect(
    waitingLabel({
      attachments: [file('a.pdf', 10)],
      lastTool: read,
      seconds: 4,
      historyTokens: null,
    }),
  ).toBe('Model analizuje plik „main.rs” (≈12 tys. znaków) · 4 s');
  expect(
    waitingLabel({
      attachments: [],
      lastTool: tool('web_search', { query: 'x' }, 'wyniki'),
      seconds: 1,
      historyTokens: null,
    }),
  ).toBe('Model analizuje wynik: web_search · 1 s');
});
