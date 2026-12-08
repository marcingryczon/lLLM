import { expect, test } from 'vitest';
import { bars, dayLabel, seconds, shortDay, shortNumber, speed } from './stats-format';
import { useLanguage } from '../../core/i18n/i18n';

const nb = (s: string) => s.replace(/\u00a0/g, ' ');

test('liczby po polsku: do 10 tys. w całości, potem tys. i mln', () => {
  expect(shortNumber(48)).toBe('48');
  expect(shortNumber(2600), 'Polish does not group 4 digits').toBe('2600');
  expect(nb(shortNumber(9_999))).toBe('9999');
  expect(nb(shortNumber(186_400))).toBe('186 tys.');
  expect(nb(shortNumber(15_400))).toBe('15,4 tys.');
  expect(nb(shortNumber(2_400_000))).toBe('2,4 mln');
});

test('czas i szybkość: sekundy z przecinkiem, brak danych = —', () => {
  expect(seconds(900)).toBe('0,9 s');
  expect(seconds(1234)).toBe('1,2 s');
  expect(seconds(null)).toBe('—');
  expect(speed(38.24)).toBe('38,2');
  expect(speed(null)).toBe('—');
});

test('daty: krótka pod osią, pełna w dymku', () => {
  expect(shortDay('2026-12-03')).toBe('3 gru');
  expect(dayLabel('2026-12-03')).toBe('czwartek, 3 grudnia');
});

test('słupki: dzień na słupek; dłuższy okres (ponad 62 dni) łączony w tygodnie', () => {
  const days = Array.from({ length: 30 }, (_, i) => ({
    day: `2026-11-${String(i + 1).padStart(2, '0')}`,
    replies: i % 3,
    tokens: 10,
  }));
  const b = bars(days);
  expect(b).toHaveLength(30);
  expect(b[2]).toEqual({
    from: '2026-11-03',
    to: '2026-11-03',
    replies: 2,
    tokens: 10,
    height: 100,
  });
  expect(b[0].height).toBe(0);

  const long = Array.from({ length: 70 }, (_, i) => {
    const d = new Date(2026, 8, 1 + i);
    const iso = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
    return { day: iso, replies: 1, tokens: 5 };
  });
  const weeks = bars(long);
  expect(weeks).toHaveLength(10);
  expect(weeks[0]).toMatchObject({
    from: '2026-09-01',
    to: '2026-09-07',
    replies: 7,
    tokens: 35,
    height: 100,
  });
  expect(weeks[9].to).toBe('2026-11-09');
});

test('po angielsku: K i M, kropka dziesiętna, angielskie miesiące', async () => {
  await useLanguage('en');
  expect(shortNumber(15_400)).toBe('15.4K');
  expect(shortNumber(186_400)).toBe('186K');
  expect(shortNumber(2_400_000)).toBe('2.4M');
  expect(shortNumber(2600)).toBe('2,600');
  expect(seconds(900)).toBe('0.9 s');
  expect(shortDay('2026-12-03')).toBe('Dec 3');
});
