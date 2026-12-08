import { describe, expect, test } from 'vitest';
import {
  insert,
  layoutLeaves,
  leaf,
  remove,
  rects,
  separators,
  setRatio,
  splitZone,
  zoneAt,
} from './pane-layout';

describe('pane-layout: drzewo podziałów okna', () => {
  test('podział w prawo/w lewo daje połowy obok siebie, kolejność liści od lewej', () => {
    let l = leaf('a');
    l = insert(l, 'a', 'b', 'right');
    expect(layoutLeaves(l)).toEqual(['a', 'b']);
    expect(rects(l).get('a')).toEqual({ x: 0, y: 0, w: 0.5, h: 1 });
    expect(rects(l).get('b')).toEqual({ x: 0.5, y: 0, w: 0.5, h: 1 });
    l = insert(l, 'a', 'c', 'left');
    expect(layoutLeaves(l)).toEqual(['c', 'a', 'b']);
    expect(rects(l).get('c')).toEqual({ x: 0, y: 0, w: 0.25, h: 1 });
  });

  test('podział połowy w pionie daje ćwiartki (góra / dół)', () => {
    let l = insert(leaf('a'), 'a', 'b', 'right');
    l = insert(l, 'b', 'c', 'bottom');
    expect(rects(l).get('b')).toEqual({ x: 0.5, y: 0, w: 0.5, h: 0.5 });
    expect(rects(l).get('c')).toEqual({ x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
    l = insert(l, 'a', 'd', 'top');
    expect(rects(l).get('d')).toEqual({ x: 0, y: 0, w: 0.5, h: 0.5 });
    expect(rects(l).get('a')).toEqual({ x: 0, y: 0.5, w: 0.5, h: 0.5 });
    expect(layoutLeaves(l)).toEqual(['d', 'a', 'b', 'c']);
  });

  test('wstawienie przy nieznanym liściu nic nie zmienia', () => {
    const l = leaf('a');
    expect(insert(l, 'x', 'b', 'right')).toBe(l);
  });

  test('usunięcie: rodzeństwo zajmuje miejsce rodzica; ostatni liść zostaje', () => {
    let l = insert(leaf('a'), 'a', 'b', 'right');
    l = insert(l, 'b', 'c', 'bottom');
    l = remove(l, 'b');
    expect(layoutLeaves(l)).toEqual(['a', 'c']);
    expect(rects(l).get('c')).toEqual({ x: 0.5, y: 0, w: 0.5, h: 1 });
    l = remove(l, 'a');
    expect(l).toEqual(leaf('c'));
    expect(remove(l, 'c')).toEqual(leaf('c'));
  });

  test('separatory: jeden na podział, z kierunkiem, obszarem i udziałem; setRatio z minimum', () => {
    let l = insert(leaf('a'), 'a', 'b', 'right');
    l = insert(l, 'b', 'c', 'bottom');
    const seps = separators(l);
    expect(seps.map((s) => [s.path, s.dir, s.ratio])).toEqual([
      ['', 'row', 0.5],
      ['b', 'col', 0.5],
    ]);
    expect(seps[1].area).toEqual({ x: 0.5, y: 0, w: 0.5, h: 1 });
    l = setRatio(l, 'b', 0.7, 0.2);
    expect(rects(l).get('b')!.h).toBeCloseTo(0.7);
    l = setRatio(l, '', 0.01, 0.2);
    expect(rects(l).get('a')!.w).toBeCloseTo(0.2);
    l = setRatio(l, '', 2, 0.2);
    expect(rects(l).get('a')!.w).toBeCloseTo(0.8);
  });

  test('strefa upuszczenia: krawędź pod kursorem albo środek', () => {
    expect(zoneAt(0.1, 0.5)).toBe('left');
    expect(zoneAt(0.9, 0.5)).toBe('right');
    expect(zoneAt(0.5, 0.1)).toBe('top');
    expect(zoneAt(0.5, 0.95)).toBe('bottom');
    expect(zoneAt(0.5, 0.5)).toBe('center');
    expect(zoneAt(0.6, 0.45)).toBe('center');
  });

  test('„Otwórz obok”: szeroki panel dzieli się w prawo, wąski w dół (ćwiartki)', () => {
    expect(splitZone({ x: 0, y: 0, w: 1, h: 1 })).toBe('right');
    expect(splitZone({ x: 0.5, y: 0, w: 0.5, h: 1 })).toBe('bottom');
    expect(splitZone({ x: 0.5, y: 0, w: 0.5, h: 0.5 })).toBe('right');
  });
});
