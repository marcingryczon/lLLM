import { describe, expect, it, test } from 'vitest';
import { backupLine, importSummary, nextBackup, plural } from './data';
import type { ImportReport } from '../../core/types';

const report = (r: Partial<ImportReport>): ImportReport => ({
  sessions: 0,
  sessionsSkipped: 0,
  messages: 0,
  memory: 0,
  memorySkipped: 0,
  settings: false,
  ...r,
});

test('polska liczba mnoga: 1 rozmowa, 2–4 rozmowy, 5+ i 12–14 rozmów, 22 rozmowy', () => {
  const r = (n: number) => `${n} ${plural(n, 'rozmowę', 'rozmowy', 'rozmów')}`;
  expect([1, 2, 4, 5, 12, 14, 22, 25, 0].map(r)).toEqual([
    '1 rozmowę',
    '2 rozmowy',
    '4 rozmowy',
    '5 rozmów',
    '12 rozmów',
    '14 rozmów',
    '22 rozmowy',
    '25 rozmów',
    '0 rozmów',
  ]);
});

test('wynik importu mówi, co dodano i co pominięto', () => {
  expect(importSummary(report({ sessions: 12, memory: 4, sessionsSkipped: 3 }))).toBe(
    'Zaimportowano 12 rozmów i 4 wpisy pamięci · 3 rozmowy pominięte (już są)',
  );
  expect(importSummary(report({ sessions: 1, settings: true }))).toBe(
    'Zaimportowano 1 rozmowę i ustawienia',
  );
  expect(importSummary(report({ sessions: 2, memory: 1, settings: true }))).toBe(
    'Zaimportowano 2 rozmowy, 1 wpis pamięci i ustawienia',
  );
  expect(importSummary(report({ sessionsSkipped: 1, memorySkipped: 2 }))).toBe(
    'Nic nowego do zaimportowania · 1 rozmowa pominięta (już jest) · 2 wpisy pamięci pominięte (już są)',
  );
  expect(importSummary(report({}))).toBe('Nic nowego do zaimportowania');
});

test('opis kopii bazy: kiedy ostatnia, ile kopii i ile miejsca', () => {
  const now = new Date(2026, 11, 6, 18, 0);
  const at = (d: number, h: number, m: number) => new Date(2026, 11, d, h, m).getTime();
  expect(backupLine({ dir: 'D:/x', count: 7, bytes: 43_200_000, lastMs: at(6, 9, 14) }, now)).toBe(
    'Ostatnia kopia: dziś, 9:14 · 7 kopii, 41,2 MB',
  );
  expect(backupLine({ dir: 'D:/x', count: 1, bytes: 512_000, lastMs: at(5, 21, 3) }, now)).toBe(
    'Ostatnia kopia: wczoraj, 21:03 · 1 kopia, 0,5 MB',
  );
  expect(backupLine({ dir: 'D:/x', count: 3, bytes: 3_000_000, lastMs: at(1, 8, 0) }, now)).toBe(
    'Ostatnia kopia: 1.12.2026, 8:00 · 3 kopie, 2,9 MB',
  );
  expect(backupLine({ dir: 'D:/x', count: 0, bytes: 0, lastMs: null }, now)).toBe(
    'Nie ma jeszcze żadnej kopii.',
  );
});

describe('nextBackup', () => {
  const now = new Date(2026, 11, 7, 10, 0);
  it('says when the next automatic copy comes', () => {
    expect(nextBackup(new Date(2026, 11, 7, 9, 14).getTime(), 24, now)).toBe(
      'następna około: jutro, 9:14',
    );
    expect(nextBackup(new Date(2026, 11, 7, 9, 30).getTime(), 2, now)).toBe(
      'następna około: dziś, 11:30',
    );
  });
  it('without a copy or when overdue: within a minute', () => {
    expect(nextBackup(null, 24, now)).toBe('następna w ciągu minuty');
    expect(nextBackup(new Date(2026, 11, 5, 9, 0).getTime(), 24, now)).toBe(
      'następna w ciągu minuty',
    );
  });
});
