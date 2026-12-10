import { expect, test } from 'vitest';
import { currentPlan, parsePlan } from './plan';
import type { AgentToolPayload, Message } from '../../core/types';

function msg(id: number, role: string, over: Partial<Message> = {}): Message {
  return {
    id,
    role,
    content: '',
    toolCalls: null,
    toolCallId: null,
    toolName: null,
    isError: 0,
    timestamp: id,
    cancelled: false,
    reasoning: null,
    reasoningMs: null,
    model: null,
    attachments: [],
    stats: null,
    checkpoint: null,
    ...over,
  };
}

const call = (id: string, items: unknown) =>
  JSON.stringify([
    {
      id,
      type: 'function',
      function: { name: 'update_plan', arguments: JSON.stringify({ items }) },
    },
  ]);

test('kroki i stany jak w plan.rs (nazwy pól i stanów bywają różne)', () => {
  expect(
    parsePlan(
      JSON.stringify({
        items: [
          { text: 'A', status: 'done' },
          { step: 'B', status: 'in-progress' },
          { title: 'C', status: 'todo' },
          { text: 'D', status: 'completed' },
          'E',
        ],
      }),
    ),
  ).toEqual([
    { text: 'A', status: 'done' },
    { text: 'B', status: 'in_progress' },
    { text: 'C', status: 'pending' },
    { text: 'D', status: 'done' },
    { text: 'E', status: 'pending' },
  ]);
  expect(parsePlan('{"items": []}')).toBeNull();
  expect(parsePlan('nie json')).toBeNull();
  expect(parsePlan('{"items": [{"text": " "}]}')).toBeNull();
});

test('plan bieżącego zadania: ostatnie update_plan od ostatniej wiadomości użytkownika, także na żywo', () => {
  const messages = [
    msg(1, 'user'),
    msg(2, 'assistant', { toolCalls: call('c1', [{ text: 'stary', status: 'pending' }]) }),
    msg(3, 'tool', { toolCallId: 'c1', toolName: 'update_plan' }),
    msg(4, 'user'),
    msg(5, 'assistant', {
      toolCalls: call('c2', [
        { text: 'A', status: 'in_progress' },
        { text: 'B', status: 'pending' },
      ]),
    }),
    msg(6, 'tool', { toolCallId: 'c2', toolName: 'update_plan' }),
  ];
  expect(currentPlan(messages, [])?.map((i) => i.text)).toEqual(['A', 'B']);
  expect(currentPlan(messages.slice(0, 4), []), 'a new task starts without a plan').toBeNull();

  const live = (status: string, items: unknown): AgentToolPayload =>
    ({
      sessionId: 's1',
      callId: 'c9',
      name: 'update_plan',
      arguments: JSON.stringify({ items }),
      status,
    }) as AgentToolPayload;
  const next = [
    { text: 'A', status: 'done' },
    { text: 'B', status: 'in_progress' },
  ];
  expect(currentPlan(messages, [live('done', next)])?.map((i) => i.status)).toEqual([
    'done',
    'in_progress',
  ]);
  expect(
    currentPlan(messages, [live('error', [])])?.map((i) => i.status),
    'a refused update changes nothing',
  ).toEqual(['in_progress', 'pending']);
});

test('lista nazwana todos/tasks i pola task/description też są planem', () => {
  const plan = parsePlan(
    JSON.stringify({
      todos: [
        { task: 'A', status: 'pending' },
        { description: 'B', status: 'done' },
      ],
    }),
  );
  expect(plan?.map((i) => i.text)).toEqual(['A', 'B']);
  expect(parsePlan(JSON.stringify({ tasks: ['X'] }))?.length).toBe(1);
});
