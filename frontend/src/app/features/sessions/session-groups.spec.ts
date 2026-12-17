import { describe, expect, it } from 'vitest';
import { firstRows, groupSessions } from './session-groups';
import type { Session } from '../../core/types';

const now = new Date(2026, 11, 6, 18, 0);
const at = (d: number, h = 12) => new Date(2026, 11, d, h).getTime();
const s = (id: string, updatedAt: number, pinnedAt?: number): Session => ({
  id,
  title: id,
  createdAt: 0,
  updatedAt,
  projectDir: null,
  pinnedAt,
});

describe('groupSessions', () => {
  it('przypięte na górze w kolejności przypięcia, reszta w grupach dat od najnowszej; puste grupy pominięte', () => {
    const groups = groupSessions(
      [
        s('dzis-rano', at(6, 8)),
        s('dzis-wieczor', at(6, 17)),
        s('przypieta-pozniej', at(1), 200),
        s('wczoraj', at(5)),
        s('tydzien', at(1)),
        s('przypieta-wczesniej', at(6, 9), 100),
        s('stara', new Date(2026, 9, 20).getTime()),
      ],
      now,
    );
    expect(groups.map((g) => [g.label, g.sessions.map((x) => x.id)])).toEqual([
      ['Przypięte', ['przypieta-wczesniej', 'przypieta-pozniej']],
      ['Dziś', ['dzis-wieczor', 'dzis-rano']],
      ['Wczoraj', ['wczoraj']],
      ['Ostatnie 7 dni', ['tydzien']],
      ['Starsze', ['stara']],
    ]);
  });

  it('granica tygodnia: 6 dni temu to jeszcze ostatnie 7 dni, 7 dni temu już starsze', () => {
    const labels = groupSessions(
      [s('6', new Date(2026, 10, 30).getTime()), s('7', new Date(2026, 10, 29).getTime())],
      now,
    ).flatMap((g) => g.sessions.map((x) => `${x.id}:${g.label}`));
    expect(labels).toContain('6:Ostatnie 7 dni');
    expect(labels).toContain('7:Starsze');
  });

  it('podzadania stoją zaraz pod rozmową, która je zleciła (w jej grupie); bez rodzica — jak zwykłe', () => {
    const now = new Date(2026, 11, 8, 12);
    const at = (h: number) => new Date(2026, 11, 8, h).getTime();
    const yesterday = new Date(2026, 11, 7, 12).getTime();
    const s = (id: string, updatedAt: number, parentId?: string) =>
      ({
        id,
        title: id,
        createdAt: 1,
        updatedAt,
        projectDir: null,
        ...(parentId ? { parentId } : {}),
      }) as Session;
    const groups = groupSessions(
      [
        s('A', yesterday),
        s('B1', at(11), 'A'),
        s('X', at(10)),
        s('B2', at(9), 'A'),
        s('O', at(8), 'gone'),
      ],
      now,
    );
    expect(groups.map((g) => [g.label, g.sessions.map((x) => x.id)])).toEqual([
      ['Dziś', ['X', 'O']],
      ['Wczoraj', ['A', 'B1', 'B2']],
    ]);
  });
});

describe('firstRows', () => {
  it('zostawia pierwsze n wierszy w kolejności sekcji; sekcja bez wierszy znika', () => {
    const groups = [
      { label: 'A', sessions: [s('a1', 1), s('a2', 1)] },
      { label: 'B', sessions: [s('b1', 1), s('b2', 1)] },
      { label: 'C', sessions: [s('c1', 1)] },
    ];
    const cut = firstRows(groups, 3);
    expect(cut.map((g) => [g.label, g.sessions.map((x) => x.id)])).toEqual([
      ['A', ['a1', 'a2']],
      ['B', ['b1']],
    ]);
    expect(firstRows(groups, 10), 'everything fits: the same groups').toBe(groups);
  });
});
