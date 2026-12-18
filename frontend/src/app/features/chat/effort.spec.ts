import { expect, test } from 'vitest';
import { effortLabel } from './effort';

test('poziomy są pokazywane tak, jak je wpisano (nieprzetłumaczone)', () => {
  expect(['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max'].map(effortLabel)).toEqual([
    'none',
    'minimal',
    'low',
    'medium',
    'high',
    'xhigh',
    'max',
  ]);
});
