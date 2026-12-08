import { describe, expect, it } from 'vitest';
import { countLabel, roleLabel, whenLabel } from './search';

describe('okno szukania — etykiety', () => {
  const now = new Date(2026, 11, 6, 18, 30);

  it('data wyniku: dziś z godziną, wczoraj, dzień i miesiąc, rok gdy inny', () => {
    expect(whenLabel(new Date(2026, 11, 6, 14, 2).getTime(), now)).toBe('dziś 14:02');
    expect(whenLabel(new Date(2026, 11, 5, 9, 0).getTime(), now)).toBe('wczoraj');
    expect(whenLabel(new Date(2026, 11, 2, 9, 0).getTime(), now)).toBe('2 gru');
    expect(whenLabel(new Date(2025, 4, 17, 9, 0).getTime(), now)).toBe('17 maj 2025');
  });

  it('rola wiadomości i liczba wyników po polsku', () => {
    expect([roleLabel('user'), roleLabel('assistant'), roleLabel('file'), roleLabel('')]).toEqual([
      'Ty',
      'Asystent',
      'Plik',
      '',
    ]);
    expect([countLabel(1, 1), countLabel(3, 3), countLabel(7, 7), countLabel(50, 63)]).toEqual([
      '1 wynik',
      '3 wyniki',
      '7 wyników',
      '50 z 63 wyników',
    ]);
  });
});
