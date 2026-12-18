import { describe, expect, it, vi } from 'vitest';
import { AppState } from '../../core/app-state';
import type { TauriService } from '../../core/tauri.service';
import type { AppSettings, ModelCapabilities, ModelCheck, ProbeItem } from '../../core/types';
import { ModelCheckModel } from './model-check.model';

const row = (part: ProbeItem['part'], verdict: ProbeItem['verdict']): ProbeItem => ({
  part,
  sent: 'wysłane',
  observed: 'widziane',
  verdict,
});

const check = (part: ModelCheck['part'], works: boolean): ModelCheck => ({
  server: 'http://h:5000/v1',
  model: 'm',
  part,
  works,
});

function make(confirmed: ModelCheck[] = []) {
  let saved = confirmed;
  const described = (): ModelCapabilities => ({ confirmed: saved }) as unknown as ModelCapabilities;
  const settingsWith = (list: ModelCheck[]) => ({ modelChecks: list }) as unknown as AppSettings;
  const tauri = {
    probeModel: vi.fn(async () => [
      row('answer', 'works'),
      row('tools', 'fails'),
      row('usage', 'unknown'),
    ]),
    modelCapabilities: vi.fn(async () => described()),
    setModelCheck: vi.fn(async (_m: string, part: ModelCheck['part'], works: boolean | null) => {
      saved = saved.filter((c) => c.part !== part);
      if (works !== null) saved = [...saved, check(part, works)];
      return settingsWith(saved);
    }),
    forgetModelChecks: vi.fn(async () => {
      saved = [];
      return settingsWith(saved);
    }),
  };
  const state = new AppState();
  const model = new ModelCheckModel(tauri as unknown as TauriService, state);
  return { model, tauri, state };
}

describe('ModelCheckModel', () => {
  it('runs the check and keeps nothing until a row is confirmed', async () => {
    const { model, tauri } = make();
    await model.run('m');
    expect(tauri.probeModel).toHaveBeenCalledWith('m');
    expect(model.rows()?.map((r) => r.part)).toEqual(['answer', 'tools', 'usage']);
    expect(tauri.setModelCheck).not.toHaveBeenCalled();
    expect(model.running()).toBe(false);
  });

  it('accepts a verdict, corrects it by hand and forgets everything', async () => {
    const { model, tauri, state } = make();
    await model.load('m');
    expect(model.savedOf('tools')).toBeNull();
    await model.set('m', 'tools', false);
    expect(tauri.setModelCheck).toHaveBeenCalledWith('m', 'tools', false);
    expect(model.savedOf('tools')).toBe(false);
    expect(state.settings()?.modelChecks).toHaveLength(1);
    await model.set('m', 'tools', true);
    expect(model.savedOf('tools')).toBe(true);
    await model.forget('m');
    expect(model.savedOf('tools')).toBeNull();
    expect(model.confirmed()).toEqual([]);
  });

  it('a verdict can be accepted only when the check could tell', () => {
    const { model } = make();
    expect(model.acceptable(row('tools', 'fails'))).toBe(false);
    expect(model.acceptable(row('usage', 'unknown'))).toBeNull();
    expect(model.acceptable(row('answer', 'works'))).toBeNull();
    expect(model.acceptable(row('vision', 'works'))).toBe(true);
  });

  it('shows the failure of the bridge instead of the rows', async () => {
    const { model, tauri } = make();
    tauri.probeModel.mockRejectedValueOnce('brak połączenia');
    await model.run('m');
    expect(model.rows()).toBeNull();
    expect(model.error()).toContain('brak połączenia');
  });

  it('reads what was confirmed before', async () => {
    const { model } = make([check('vision', true)]);
    await model.load('m');
    expect(model.savedOf('vision')).toBe(true);
  });
});
