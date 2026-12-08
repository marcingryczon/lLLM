import { expect, test } from 'vitest';
import { findRanges, foldText } from './find';

function feed(html: string): HTMLElement {
  const el = document.createElement('div');
  el.innerHTML = html;
  return el;
}

test('foldText: wielkość liter i polskie znaki bez znaczenia, długość bez zmian', () => {
  expect(foldText('Łódź ŻÓŁW Ąę')).toBe('lodz zolw ae');
  expect(foldText('Zażółć gęślą jaźń').length).toBe('Zażółć gęślą jaźń'.length);
});

test('trafienia tylko w treści wiadomości, w kolejności, także w pogrubieniu i kodzie', () => {
  const root = feed(`
    <div class="msg"><div class="msg-role">Kontener</div><div class="msg-content"><p>Jak postawić <b>kontener</b>?</p></div></div>
    <div class="msg"><div class="msg-content"><p>W kontenerze, potem <code>docker</code> i KONTENER.</p></div>
      <div class="msg-actions">kontener</div></div>`);
  const ranges = findRanges(root, 'kontener');
  expect(ranges.map((r) => r.toString())).toEqual(['kontener', 'kontener', 'KONTENER']);
  expect(ranges[0].startContainer.parentElement?.tagName).toBe('B');
});

test('zapytanie bez polskich znaków znajduje słowo z nimi; puste zapytanie nic nie znajduje', () => {
  const root = feed(
    '<div class="msg-content">Jedziemy do Łodzi, potem do łodzi na jeziorze.</div>',
  );
  expect(findRanges(root, 'lodzi').map((r) => r.toString())).toEqual(['Łodzi', 'łodzi']);
  expect(findRanges(root, '  ')).toEqual([]);
  expect(findRanges(root, 'aaa')).toEqual([]);
});

test('trafienia nie nachodzą na siebie', () => {
  const root = feed('<div class="msg-content">aaaa</div>');
  expect(findRanges(root, 'aa').map((r) => [r.startOffset, r.endOffset])).toEqual([
    [0, 2],
    [2, 4],
  ]);
});
