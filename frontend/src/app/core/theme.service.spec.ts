import { beforeEach, describe, expect, it } from 'vitest';
import { ThemeService } from './theme.service';

describe('ThemeService', () => {
  let svc: ThemeService;

  beforeEach(() => {
    document.documentElement.removeAttribute('data-theme');
    localStorage.clear();
    svc = new ThemeService();
  });

  it('init defaults to system resolution', () => {
    svc.init();
    // jsdom matchMedia: no 'light' match unless emulated -> should end on 'dark'
    const applied = document.documentElement.dataset['theme'];
    expect(['dark', 'light']).toContain(applied);
  });

  it('explicit dark overrides the system', () => {
    svc.set('dark');
    expect(document.documentElement.dataset['theme']).toBe('dark');
    expect(localStorage.getItem('llm.theme')).toBe('dark');
  });

  it('explicit light overrides the system', () => {
    svc.set('light');
    expect(document.documentElement.dataset['theme']).toBe('light');
  });

  it('system removes the override attribute', () => {
    svc.set('light');
    svc.set('system');
    const present = document.documentElement.hasAttribute('data-theme');
    expect(present).toBe(false);
    expect(localStorage.getItem('llm.theme')).toBe('system');
  });
});
