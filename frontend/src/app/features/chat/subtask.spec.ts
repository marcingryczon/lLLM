import { describe, expect, test } from 'vitest';
import {
  SUBTASK_TOOL,
  subtaskArgs,
  subtaskStatusLabel,
  subtaskChild,
  stoppedResult,
} from './subtask';
import type { Session, SubtaskPayload } from '../../core/types';

const progress = (o: Partial<SubtaskPayload>): SubtaskPayload => ({
  sessionId: 'a',
  callId: 'c1',
  childId: 'b',
  title: 'Podzadanie: testy',
  status: 'running',
  step: 0,
  tool: null,
  ...o,
});

describe('podzadania w czacie', () => {
  test('tytuł i zadanie z argumentów wywołania (jak delegate::parse)', () => {
    expect(SUBTASK_TOOL).toBe('delegate_task');
    expect(subtaskArgs('{"task":"Przejrzyj testy\\ni wypisz braki","write":true}')).toEqual({
      title: 'Przejrzyj testy',
      task: 'Przejrzyj testy\ni wypisz braki',
      write: true,
    });
    expect(subtaskArgs('{"task":"x","title":"  Testy "}').title).toBe('Testy');
    expect(subtaskArgs('nie json')).toEqual({ title: 'Podzadanie', task: '', write: false });
    expect(subtaskArgs(JSON.stringify({ task: 'a'.repeat(100) })).title).toHaveLength(60);
  });

  test('etykieta stanu: krok i narzędzie, zgoda, koniec', () => {
    expect(subtaskStatusLabel(progress({ step: 0 }))).toBe('uruchamianie…');
    expect(subtaskStatusLabel(progress({ step: 4, tool: 'read_file' }))).toBe('krok 4 · read_file');
    expect(subtaskStatusLabel(progress({ status: 'pending', step: 2, tool: 'edit_file' }))).toBe(
      'czeka na zgodę',
    );
    expect(subtaskStatusLabel(progress({ status: 'done' }))).toBe('gotowe');
    expect(subtaskStatusLabel(progress({ status: 'cancelled' }))).toBe('przerwane');
    expect(subtaskStatusLabel(progress({ status: 'error' }))).toBe('błąd');
    expect(subtaskStatusLabel(undefined)).toBe('gotowe');
  });

  test('rozmowa podzadania: z listy sesji (po wczytaniu) albo ze zdarzenia postępu', () => {
    const sessions = [
      {
        id: 'b',
        title: 'Podzadanie: testy',
        createdAt: 1,
        updatedAt: 1,
        projectDir: null,
        parentId: 'a',
        parentCallId: 'c1',
      },
    ] as Session[];
    expect(subtaskChild('c1', sessions, {})).toBe('b');
    expect(subtaskChild('c2', sessions, { x: progress({ callId: 'c2', childId: 'x' }) })).toBe('x');
    expect(subtaskChild('c3', sessions, {})).toBeNull();
  });
});

describe('stoppedResult', () => {
  test('a subtask stopped by the user is told by the mark, in any language', () => {
    expect(stoppedResult('⏹ Subtask “X” was stopped by the user.')).toBe(true);
    expect(stoppedResult('⏹ Podzadanie „X” zostało przerwane.')).toBe(true);
    expect(stoppedResult('Podzadanie „X” zakończyło się bez odpowiedzi.')).toBe(false);
    expect(stoppedResult(undefined)).toBe(false);
  });
});
