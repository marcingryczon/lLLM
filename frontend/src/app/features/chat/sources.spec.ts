import { expect, test } from 'vitest';
import { sourcesByAnswer } from './sources';
import type { Message } from '../../core/types';

let nextId = 1;
function m(role: string, content: string, extra: Partial<Message> = {}): Message {
  return {
    id: nextId++,
    role,
    content,
    toolCalls: null,
    toolCallId: null,
    toolName: null,
    isError: 0,
    timestamp: 0,
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    model: null,
    attachments: [],
    stats: null,
    checkpoint: null,
    ...extra,
  };
}
const search = (out: string, isError = 0) => m('tool', out, { toolName: 'web_search', isError });
const fetched = (out: string, isError = 0) => m('tool', out, { toolName: 'fetch_url', isError });
const call = () => m('assistant', '', { toolCalls: '[]' });

const RESULTS = [
  '1. Tauri 2 – start\nhttps://tauri.app/start/\nBuild smaller, faster apps.',
  '2. Rust\nhttps://www.rust-lang.org/\nA language.',
].join('\n\n');

test('przeczytane strony są źródłami odpowiedzi; tytuł z wyników wyszukiwania', () => {
  const answer = m('assistant', 'Tauri 2 wyszedł…');
  const msgs = [
    m('user', 'Co nowego w Tauri?'),
    call(),
    search(RESULTS),
    call(),
    fetched('https://tauri.app/start/\n\nTreść strony'),
    fetched('https://blog.example.com/post\n\nInna treść'),
    fetched('Nie udało się pobrać strony: timeout', 1),
    answer,
  ];
  expect(sourcesByAnswer(msgs).get(answer.id)).toEqual([
    { url: 'https://tauri.app/start/', title: 'Tauri 2 – start', host: 'tauri.app', read: true },
    {
      url: 'https://blog.example.com/post',
      title: 'blog.example.com',
      host: 'blog.example.com',
      read: true,
    },
  ]);
});

test('bez czytania stron źródłami są wyniki wyszukiwania (najwyżej 5)', () => {
  const many = Array.from(
    { length: 8 },
    (_, i) => `${i + 1}. Wynik ${i + 1}\nhttps://s${i + 1}.pl/\nopis`,
  ).join('\n\n');
  const answer = m('assistant', 'Odpowiedź');
  const got = sourcesByAnswer([m('user', 'pytanie'), call(), search(many), answer]).get(answer.id)!;
  expect(got.length).toBe(5);
  expect(got[0]).toEqual({ url: 'https://s1.pl/', title: 'Wynik 1', host: 's1.pl', read: false });
});

test('każda odpowiedź ma swoje źródła; bez internetu — brak', () => {
  const a1 = m('assistant', 'Pierwsza');
  const a2 = m('assistant', 'Druga');
  const a3 = m('assistant', 'Trzecia');
  const map = sourcesByAnswer([
    m('user', 'q1'),
    call(),
    fetched('https://a.pl/\n\nx'),
    a1,
    m('user', 'q2'),
    call(),
    fetched('https://b.pl/x\n\ny'),
    fetched('https://b.pl/x\n\ny'),
    a2,
    m('user', 'q3'),
    a3,
    search('Brak wyników dla „x”.'),
  ]);
  expect(map.get(a1.id)!.map((s) => s.url)).toEqual(['https://a.pl/']);
  expect(map.get(a2.id)!.map((s) => s.url)).toEqual(['https://b.pl/x']);
  expect(map.has(a3.id)).toBe(false);
});

test('adresy inne niż http(s) nie są źródłami', () => {
  const answer = m('assistant', 'x');
  const map = sourcesByAnswer([m('user', 'q'), fetched('javascript:alert(1)\n\nx'), answer]);
  expect(map.has(answer.id)).toBe(false);
});
