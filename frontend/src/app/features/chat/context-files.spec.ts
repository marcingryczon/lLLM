import { expect, test } from 'vitest';
import { contextLabel, contextPaths } from './context-files';

test('older entries and an attachment read as before', () => {
  expect(
    contextLabel([
      { name: 'umowa.pdf', parts: 3 },
      { name: 'regulamin.docx', parts: 1 },
    ]),
  ).toBe('umowa.pdf (3), regulamin.docx (1)');
  expect(contextPaths([{ name: 'umowa.pdf', parts: 3 }])).toBe('');
});

test('two files of one name get their folder, a changed one says so', () => {
  const files = [
    { name: 'README.md', parts: 1, path: 'C:\\docs\\Alpha\\README.md', base: 'b', modified: 1 },
    {
      name: 'README.md',
      parts: 2,
      path: 'C:\\docs\\Beta\\README.md',
      base: 'b',
      modified: 1,
      changed: true,
    },
    { name: 'urlopy.md', parts: 1, path: '/home/kadry/urlopy.md', base: 'b', modified: 1 },
  ];
  expect(contextLabel(files)).toBe(
    'README.md — Alpha (1), README.md — Beta (2, zmieniony później), urlopy.md (1)',
  );
  expect(contextPaths(files)).toBe(
    'C:\\docs\\Alpha\\README.md\nC:\\docs\\Beta\\README.md\n/home/kadry/urlopy.md',
  );
});

test('the same folder name twice falls back to the whole path', () => {
  const files = [
    { name: 'a.md', parts: 1, path: '/x/docs/a.md' },
    { name: 'a.md', parts: 1, path: '/y/docs/a.md' },
  ];
  expect(contextLabel(files)).toBe('a.md — /x/docs/a.md (1), a.md — /y/docs/a.md (1)');
});
