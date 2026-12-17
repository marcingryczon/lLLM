import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { TestBed } from '@angular/core/testing';
import { ContextMenuService, MenuItem } from './context-menu';
import { TauriService } from './tauri.service';

let menu: ContextMenuService;
const openUrl = vi.fn(() => Promise.resolve());
let copied: string[];

beforeEach(() => {
  TestBed.configureTestingModule({ providers: [{ provide: TauriService, useValue: { openUrl } }] });
  menu = TestBed.inject(ContextMenuService);
  copied = [];
  vi.spyOn(navigator.clipboard, 'writeText').mockImplementation((s) => {
    copied.push(s);
    return Promise.resolve();
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  document.getElementById('spot')?.remove();
  window.getSelection()?.removeAllRanges();
});

function rightClick(html: string, selector: string, own: MenuItem[] = [], shiftKey = false) {
  document.getElementById('spot')?.remove();
  const spot = document.createElement('div');
  spot.id = 'spot';
  spot.innerHTML = html;
  document.body.append(spot);
  const el = spot.querySelector<HTMLElement>(selector)!;
  el.addEventListener('contextmenu', (e) => menu.openAt(e, own), { once: true });
  const send = () => {
    const init = { bubbles: true, cancelable: true, clientX: 5, clientY: 6, shiftKey };
    const event = new MouseEvent('contextmenu', init);
    el.dispatchEvent(event);
    return event;
  };
  return { el, send };
}
const labels = () => menu.menu()?.entries.map((e) => e?.label ?? '—') ?? [];
const item = (label: string) => menu.menu()!.entries.find((e) => e?.label === label) as MenuItem;

test('miejsce bez akcji: żadnego menu, także tego z przeglądarki', () => {
  const event = rightClick('<p>tekst</p>', 'p').send();
  expect(event.defaultPrevented).toBe(true);
  expect(menu.menu()).toBeNull();
});

test('link, kod i zaznaczony tekst dostają swoje pozycje przed akcjami elementu', () => {
  const own = [{ label: 'Własna', run: vi.fn() }];
  rightClick('<a href="https://example.com/x">x</a>', 'a', own).send();
  expect(labels()).toEqual(['Otwórz link', 'Kopiuj adres linku', '—', 'Własna']);
  menu.close(item('Otwórz link'));
  expect(openUrl).toHaveBeenCalledWith('https://example.com/x');

  const previewed = vi.fn();
  const code = rightClick(
    '<div class="code-block"><button class="code-preview"></button><pre><code>let a</code></pre></div>',
    'code',
  );
  code.el.closest('div')!.querySelector('button')!.addEventListener('click', previewed);
  code.send();
  expect(labels()).toEqual(['Kopiuj kod', 'Podgląd']);
  menu.close(item('Podgląd'));
  expect(previewed).toHaveBeenCalledOnce();
  code.send();
  expect(menu.menu(), 'one listener per click in this test').toBeNull();

  const text = rightClick('<p>raz <b>dwa</b> trzy</p><i>obok</i>', 'b', own);
  window.getSelection()!.selectAllChildren(text.el);
  text.send();
  expect(labels()).toEqual(['Kopiuj', '—', 'Własna']);
  menu.close(item('Kopiuj'));
  expect(copied).toEqual(['dwa']);

  const other = rightClick('<p>zaznaczone</p><i>obok</i>', 'i');
  window.getSelection()!.selectAllChildren(document.querySelector('#spot p')!);
  other.send();
  expect(menu.menu(), 'a selection elsewhere').toBeNull();
});

test('pole tekstowe: wytnij, kopiuj, wklej, zaznacz wszystko; hasła nie da się skopiować', async () => {
  const field = rightClick('<input value="abc" />', 'input');
  const input = field.el as HTMLInputElement;
  field.send();
  expect(labels()).toEqual(['Wytnij', 'Kopiuj', 'Wklej', '—', 'Zaznacz wszystko']);
  expect(item('Kopiuj').disabled, 'nothing selected').toBe(true);
  menu.close(item('Zaznacz wszystko'));
  expect([input.selectionStart, input.selectionEnd]).toEqual([0, 3]);

  const blob = new Blob(['xyz'], { type: 'text/plain' });
  vi.spyOn(navigator.clipboard, 'read').mockResolvedValue([
    new ClipboardItem({ 'text/plain': blob }),
  ]);
  input.addEventListener('contextmenu', (e) => menu.openAt(e), { once: true });
  field.send();
  const heard = vi.fn();
  input.addEventListener('input', heard);
  menu.close(item('Wklej'));
  await vi.waitFor(() => expect(input.value).toBe('xyz'));
  expect(heard, 'the form hears about it').toHaveBeenCalled();

  rightClick('<input type="password" value="x" />', 'input').send();
  expect(labels()).toEqual(['Wklej', '—', 'Zaznacz wszystko']);
  rightClick('<textarea readonly>x</textarea>', 'textarea').send();
  expect(labels()).toEqual(['Kopiuj', '—', 'Zaznacz wszystko']);
  menu.close();
  rightClick('<input type="checkbox" />', 'input').send();
  expect(menu.menu()).toBeNull();
});

test('wklejony obraz trafia do pola tak jak przez Ctrl+V', async () => {
  const field = rightClick('<textarea></textarea>', 'textarea');
  const files: string[] = [];
  field.el.addEventListener('paste', (e) => {
    files.push(...Array.from(e.clipboardData!.files).map((f) => f.type));
    e.preventDefault();
  });
  vi.spyOn(navigator.clipboard, 'read').mockResolvedValue([
    new ClipboardItem({ 'image/png': new Blob(['x'], { type: 'image/png' }) }),
  ]);
  field.send();
  menu.close(item('Wklej'));
  await vi.waitFor(() => expect(files).toEqual(['image/png']));
});

test('Shift + prawy klik w polu zostawia menu przeglądarki (podpowiedzi pisowni)', () => {
  const event = rightClick('<textarea></textarea>', 'textarea', [], true).send();
  expect(event.defaultPrevented).toBe(false);
  expect(menu.menu()).toBeNull();
});
