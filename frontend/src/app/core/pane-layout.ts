/**
 * Layout of the chat panes (mockup `Czat v17`): a binary tree of splits whose leaves are panes.
 * A drop on a pane's edge splits that pane in half, so halves and quarters of the window come
 * from the same rule. Pure and generic over the leaf; `AppState` keeps one and `WorkspaceComponent`
 * draws panes and separators from `rects` / `separators` (fractions of the workspace, 0–1).
 */

export type SplitDir = 'row' | 'col';
export type Zone = 'left' | 'right' | 'top' | 'bottom' | 'center';
export type EdgeZone = Exclude<Zone, 'center'>;

export interface Leaf<T> {
  leaf: T;
}
export interface Split<T> {
  /** `row` = `a` left of `b`, `col` = `a` above `b`. */
  dir: SplitDir;
  /** Share of `a`. */
  ratio: number;
  a: Layout<T>;
  b: Layout<T>;
}
export type Layout<T> = Leaf<T> | Split<T>;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** One border between the two halves of a split; `path` ('a'/'b' steps from the root) names it. */
export interface Separator {
  path: string;
  dir: SplitDir;
  ratio: number;
  /** The area the split divides. */
  area: Rect;
}

/** A drop this close to an edge (share of the pane) splits it; further in = open in the pane. */
const EDGE = 0.3;

export function leaf<T>(value: T): Layout<T> {
  return { leaf: value };
}

function isLeaf<T>(l: Layout<T>): l is Leaf<T> {
  return 'leaf' in l;
}

/** Leaves from left to right, top to bottom. */
export function layoutLeaves<T>(l: Layout<T>): T[] {
  return isLeaf(l) ? [l.leaf] : [...layoutLeaves(l.a), ...layoutLeaves(l.b)];
}

/** Splits the leaf `target` in half; `item` takes the half on the `zone` side. */
export function insert<T>(l: Layout<T>, target: T, item: T, zone: EdgeZone): Layout<T> {
  if (isLeaf(l)) {
    if (l.leaf !== target) return l;
    const dir: SplitDir = zone === 'left' || zone === 'right' ? 'row' : 'col';
    const first = zone === 'left' || zone === 'top';
    return { dir, ratio: 0.5, a: first ? leaf(item) : l, b: first ? l : leaf(item) };
  }
  const a = insert(l.a, target, item, zone);
  const b = a === l.a ? insert(l.b, target, item, zone) : l.b;
  return a === l.a && b === l.b ? l : { ...l, a, b };
}

/** Takes a leaf out; its sibling fills the parent's place. The last leaf stays. */
export function remove<T>(l: Layout<T>, item: T): Layout<T> {
  if (isLeaf(l)) return l;
  if (isLeaf(l.a) && l.a.leaf === item) return l.b;
  if (isLeaf(l.b) && l.b.leaf === item) return l.a;
  const a = remove(l.a, item);
  const b = a === l.a ? remove(l.b, item) : l.b;
  return a === l.a && b === l.b ? l : { ...l, a, b };
}

function halves(area: Rect, s: Split<unknown>): [Rect, Rect] {
  const { x, y, w, h } = area;
  return s.dir === 'row'
    ? [
        { x, y, w: w * s.ratio, h },
        { x: x + w * s.ratio, y, w: w * (1 - s.ratio), h },
      ]
    : [
        { x, y, w, h: h * s.ratio },
        { x, y: y + h * s.ratio, w, h: h * (1 - s.ratio) },
      ];
}

/** Each leaf's place, as fractions of the whole area. */
export function rects<T>(l: Layout<T>, area: Rect = { x: 0, y: 0, w: 1, h: 1 }): Map<T, Rect> {
  if (isLeaf(l)) return new Map([[l.leaf, area]]);
  const [ra, rb] = halves(area, l);
  return new Map([...rects(l.a, ra), ...rects(l.b, rb)]);
}

/** Every split's border, outer splits first. */
export function separators<T>(
  l: Layout<T>,
  area: Rect = { x: 0, y: 0, w: 1, h: 1 },
  path = '',
): Separator[] {
  if (isLeaf(l)) return [];
  const [ra, rb] = halves(area, l);
  return [
    { path, dir: l.dir, ratio: l.ratio, area },
    ...separators(l.a, ra, path + 'a'),
    ...separators(l.b, rb, path + 'b'),
  ];
}

/** Moves the border of the split at `path`; each side keeps at least `min` of it. */
export function setRatio<T>(l: Layout<T>, path: string, ratio: number, min: number): Layout<T> {
  if (isLeaf(l)) return l;
  if (!path) return { ...l, ratio: Math.min(1 - min, Math.max(min, ratio)) };
  const [step, rest] = [path[0], path.slice(1)];
  return step === 'a'
    ? { ...l, a: setRatio(l.a, rest, ratio, min) }
    : { ...l, b: setRatio(l.b, rest, ratio, min) };
}

/** Where a drop at (`x`, `y`) — fractions of the pane — lands: the nearest edge, or the middle. */
export function zoneAt(x: number, y: number): Zone {
  const edges: [EdgeZone, number][] = [
    ['left', x],
    ['right', 1 - x],
    ['top', y],
    ['bottom', 1 - y],
  ];
  const [zone, distance] = edges.reduce((best, e) => (e[1] < best[1] ? e : best));
  return distance < EDGE ? zone : 'center';
}

/** How "Otwórz obok" splits a pane: a wide one (on a 16:9 window) to the right, a tall one down. */
export function splitZone(r: Rect): EdgeZone {
  return r.w * 16 >= r.h * 9 ? 'right' : 'bottom';
}
