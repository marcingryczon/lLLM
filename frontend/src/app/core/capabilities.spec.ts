import { expect, test, vi } from 'vitest';
import type { TauriService } from './tauri.service';
import type { ModelCapabilities } from './types';
import { Capabilities } from './capabilities';

const described = (levels: string[]): ModelCapabilities => ({
  thinking: { control: 'levels', levels, source: 'family' },
  streamUsage: { supported: true, source: 'default' },
  tools: { supported: true, source: 'default' },
  vision: { supported: true, source: 'default' },
  confirmed: [],
});

test('opis modelu przychodzi z backendu raz na model i listy; do tego czasu nic', async () => {
  const modelCapabilities = vi.fn(async (model: string) => described([`${model}-high`]));
  const caps = new Capabilities({ modelCapabilities } as unknown as TauriService);
  expect(caps.of('qwen')).toBeNull();
  expect(caps.of('qwen')).toBeNull();
  await vi.waitFor(() => expect(caps.of('qwen')?.thinking.levels).toEqual(['qwen-high']));
  expect(modelCapabilities).toHaveBeenCalledTimes(1);
  expect(modelCapabilities).toHaveBeenCalledWith('qwen', undefined, undefined);
  const lists = [{ model: '*', levels: ['low'] }];
  caps.of('qwen', { sessionId: 's1', lists });
  await vi.waitFor(() => expect(modelCapabilities).toHaveBeenCalledTimes(2));
  expect(modelCapabilities).toHaveBeenLastCalledWith('qwen', 's1', lists);
});

test('błąd mostu nie psuje widoku: brak opisu, bez ponawiania w kółko', async () => {
  const modelCapabilities = vi.fn(async () => {
    throw new Error('brak');
  });
  const caps = new Capabilities({ modelCapabilities } as unknown as TauriService);
  caps.of('m');
  await vi.waitFor(() => expect(modelCapabilities).toHaveBeenCalledTimes(1));
  await Promise.resolve();
  expect(caps.of('m')).toBeNull();
  expect(modelCapabilities).toHaveBeenCalledTimes(1);
});
