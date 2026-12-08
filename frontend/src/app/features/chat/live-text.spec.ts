import { expect, test } from 'vitest';
import { hideToolCallText } from './live-text';

const NL = String.fromCharCode(10);

test('wywołania narzędzi pisane tekstem nie są pokazywane w strumieniu odpowiedzi', () => {
  expect(
    hideToolCallText(
      'Sprawdzę.' + NL + '<tool_call>' + NL + '{"name": "read_file"}' + NL + '</tool_call>',
    ),
  ).toBe('Sprawdzę.');
  expect(hideToolCallText('Sprawdzę. <tool_call>{"name": "rea')).toBe('Sprawdzę.');
  expect(
    hideToolCallText('A <function=write_file><parameter=path>x</parameter></function> B'),
  ).toBe('A  B');
  expect(hideToolCallText('Ok [TOOL_CALLS][{"name": "x"}]')).toBe('Ok');
  expect(hideToolCallText('Zwykła odpowiedź z <b>tagiem</b>.')).toBe(
    'Zwykła odpowiedź z <b>tagiem</b>.',
  );
});
