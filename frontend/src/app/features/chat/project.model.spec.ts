import { TestBed } from '@angular/core/testing';
import { Injector, runInInjectionContext } from '@angular/core';
import { expect, test, vi } from 'vitest';
import { AppState } from '../../core/app-state';
import { TauriService } from '../../core/tauri.service';
import type { Session } from '../../core/types';
import { branchName, ProjectModel } from './project.model';

test('nazwa gałęzi z tytułu rozmowy', () => {
  expect(branchName('Nowy ekran: żółta łódź!')).toBe('nowy-ekran-zolta-lodz');
  expect(branchName('…')).toBe('');
});

function setup() {
  const tauri = new TauriService();
  tauri.projectKit = async () => [];
  tauri.projectCheck = async () => ({ command: '', enabled: false, suggestions: [] });
  tauri.gitBranches = async () => null;
  tauri.setSessionFolders = vi.fn(async () => {});
  const state = new AppState();
  state.setSessionId('s1');
  state.sessionList.set([{ id: 's1', title: 'Nowy koszyk' } as Session]);
  state.setFolders(['D:/sklep', 'D:/api']);
  const model = runInInjectionContext(
    TestBed.inject(Injector),
    () => new ProjectModel(state, tauri, () => false, vi.fn()),
  );
  return { tauri, state, model };
}

test('rozmowa przechodzi do swojej kopii projektu i wraca po jej usunięciu', async () => {
  const { tauri, state, model } = setup();
  expect(model.suggestedCopy()).toBe('nowy-koszyk');
  const copy = 'D:/sklep-worktrees/sklep-nowy-koszyk';
  tauri.createProjectCopy = vi.fn(async () => copy);
  await model.createCopy('nowy-koszyk');
  expect(tauri.createProjectCopy).toHaveBeenCalledWith('D:/sklep', 'nowy-koszyk');
  expect(state.folders()).toEqual([copy, 'D:/api']);
  expect(tauri.setSessionFolders).toHaveBeenLastCalledWith('s1', [copy, 'D:/api']);

  tauri.mergeProjectCopy = vi.fn(async () => 'main');
  await model.mergeCopy();
  expect(model.branchNotice()).toContain('main');
  tauri.removeProjectCopy = vi.fn(async () => 'D:/sklep');
  await model.removeCopy();
  expect(state.folders()).toEqual(['D:/sklep', 'D:/api']);
});

test('odmowa gita zostaje w menu, folder się nie zmienia', async () => {
  const { tauri, state, model } = setup();
  tauri.removeProjectCopy = () => Promise.reject('niezatwierdzone zmiany');
  await model.removeCopy();
  expect(model.branchError()).toBe('niezatwierdzone zmiany');
  expect(model.branchLocked()).toBe(false);
  expect(state.project()).toBe('D:/sklep');
});
