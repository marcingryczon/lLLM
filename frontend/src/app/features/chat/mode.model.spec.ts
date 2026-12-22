import { describe, expect, it, vi } from 'vitest';
import { AppState } from '../../core/app-state';
import type { TauriService } from '../../core/tauri.service';
import type { AppSettings } from '../../core/types';
import { ModeModel } from './mode.model';

/** The bridge calls in the order they were made. */
function setup(sessionId: string | null = 's1') {
  const calls: string[] = [];
  const record =
    (name: string) =>
    (_id: string, on: boolean): Promise<void> => {
      calls.push(`${name}:${on}`);
      return Promise.resolve();
    };
  const tauri = {
    knowledgeBases: () => Promise.resolve([]),
    setSessionAgent: vi.fn(record('agent')),
    setSessionReadOnly: vi.fn(record('readOnly')),
    setSessionAutonomous: vi.fn(record('autonomous')),
    setSessionInProject: vi.fn(record('inProject')),
    setSessionLeanTools: vi.fn(record('lean')),
    setSessionMcpOff: vi.fn((_id: string, off: string[]) => {
      calls.push(`mcpOff:${off.join(',')}`);
      return Promise.resolve();
    }),
  } as unknown as TauriService;
  const state = new AppState();
  state.settings.set({ agentEnabled: false } as AppSettings);
  if (sessionId) state.setSessionId(sessionId);
  const fail = vi.fn();
  return { mode: new ModeModel(state, tauri, fail), state, calls, fail, tauri };
}

describe('ModeModel: serwery MCP rozmowy', () => {
  const servers = [
    { id: 'a', name: 'lmock', transport: 'stdio' },
    { id: 'b', name: 'blender', transport: 'stdio' },
  ] as unknown as AppSettings['mcpServers'];

  it('pokazuje zapisane serwery z ich stanem i zapisuje wyłączenie w rozmowie', async () => {
    localStorage.removeItem('lllm.mcpOff');
    const { mode, state, calls } = setup();
    state.settings.set({ agentEnabled: true, mcpServers: servers } as AppSettings);
    expect(mode.mcpItems()).toEqual([
      { id: 'a', name: 'lmock', on: true },
      { id: 'b', name: 'blender', on: true },
    ]);
    await mode.toggleMcp('b');
    expect(calls).toEqual(['mcpOff:b']);
    expect(mode.mcpItems()[1].on).toBe(false);
    await mode.toggleMcp('b');
    expect(calls).toEqual(['mcpOff:b', 'mcpOff:']);
    expect(mode.mcpItems().every((i) => i.on)).toBe(true);
    localStorage.removeItem('lllm.mcpOff');
  });

  it('serwer wyłączony w ustawieniach nie występuje w menu rozmowy', () => {
    const { mode, state } = setup();
    const withOff = [servers![0], { ...servers![1], disabled: true }] as AppSettings['mcpServers'];
    state.settings.set({ agentEnabled: true, mcpServers: withOff } as AppSettings);
    expect(mode.mcpItems().map((i) => i.name)).toEqual(['lmock']);
  });

  it('nowa rozmowa zapisze wybór dopiero z pierwszym pytaniem, ale zapamięta go jako domyślny', async () => {
    localStorage.removeItem('lllm.mcpOff');
    const { mode, state, calls } = setup(null);
    state.settings.set({ agentEnabled: true, mcpServers: servers } as AppSettings);
    await mode.toggleMcp('a');
    expect(calls).toEqual([]);
    expect(state.sessionMcpOff()).toEqual(['a']);
    expect(localStorage.getItem('lllm.mcpOff')).toBe('["a"]');
    localStorage.removeItem('lllm.mcpOff');
  });

  it('błąd zapisu cofa przełącznik i zgłasza go', async () => {
    localStorage.removeItem('lllm.mcpOff');
    const { mode, state, fail, tauri } = setup();
    state.settings.set({ agentEnabled: true, mcpServers: servers } as AppSettings);
    (tauri.setSessionMcpOff as ReturnType<typeof vi.fn>).mockRejectedValueOnce('zły zapis');
    await mode.toggleMcp('a');
    expect(state.sessionMcpOff()).toEqual([]);
    expect(fail).toHaveBeenCalledWith('zły zapis');
    localStorage.removeItem('lllm.mcpOff');
  });

  it('serwery usunięte z ustawień nie liczą się jako wyłączone', () => {
    const { mode, state } = setup();
    state.settings.set({ agentEnabled: true, mcpServers: servers } as AppSettings);
    state.sessionMcpOff.set(['b', 'gone']);
    expect(mode.mcpOffCount()).toBe(1);
  });
});

describe('ModeModel', () => {
  it('„w projekcie” włącza się od razu i wyklucza pełny dostęp oraz „Tylko odczyt”', async () => {
    const { mode, state, calls } = setup();
    await mode.setAutonomous(true);
    calls.length = 0;
    await mode.setMode('project');
    expect(mode.mode()).toBe('project');
    expect(state.sessionAutonomous()).toBe(false);
    expect(calls).toEqual(['autonomous:false', 'inProject:true']);
    calls.length = 0;
    await mode.setMode('read-only');
    expect(mode.mode()).toBe('read-only');
    expect(calls).toEqual(['inProject:false', 'readOnly:true']);
    await mode.setMode('project');
    await mode.setAutonomous(true);
    expect(state.sessionInProject()).toBe(false);
  });

  it('tryb autonomiczny najpierw pyta: wybór z menu niczego nie włącza', async () => {
    const { mode, calls } = setup();
    await mode.setMode('autonomous');
    expect(mode.confirmAutonomous()).toBe(true);
    expect(mode.mode()).toBe('chat');
    expect(calls).toEqual([]);
  });

  it('po potwierdzeniu włącza agenta, wyłącza „Tylko odczyt” i zapisuje to w rozmowie', async () => {
    const { mode, state, calls } = setup();
    await mode.setMode('read-only');
    calls.length = 0;
    await mode.setAutonomous(true);
    expect(mode.mode()).toBe('autonomous');
    expect(state.sessionReadOnly()).toBe(false);
    expect(mode.confirmAutonomous()).toBe(false);
    expect(calls).toEqual(['autonomous:true']);
  });

  it('z autonomicznego do agenta: najpierw wyłącza autonomię, nic nie działa luźniej po drodze', async () => {
    const { mode, calls } = setup();
    await mode.setAutonomous(true);
    calls.length = 0;
    await mode.setMode('agent');
    expect(mode.mode()).toBe('agent');
    expect(calls[0]).toBe('autonomous:false');
    calls.length = 0;
    await mode.setMode('chat');
    await mode.setMode('agent');
    expect(mode.mode(), 'turning the agent on again never brings autonomy back').toBe('agent');
    expect(calls).not.toContain('autonomous:true');
  });

  it('z autonomicznego do „Tylko odczyt”: ograniczenie przed zmianą trybu', async () => {
    const { mode, calls } = setup();
    await mode.setAutonomous(true);
    calls.length = 0;
    await mode.setMode('read-only');
    expect(mode.mode()).toBe('read-only');
    expect(calls).toEqual(['autonomous:false', 'readOnly:true']);
  });

  it('„Mniej narzędzi” zapisuje się w rozmowie; nowa rozmowa trzyma to do pierwszej wiadomości', async () => {
    const { mode, state, calls } = setup();
    await mode.toggleLean();
    expect(mode.lean()).toBe(true);
    expect(calls).toEqual(['lean:true']);
    await mode.toggleLean();
    expect(state.sessionLeanTools()).toBe(false);
    expect(calls).toEqual(['lean:true', 'lean:false']);

    const fresh = setup(null);
    await fresh.mode.toggleLean();
    expect(fresh.state.sessionLeanTools()).toBe(true);
    expect(fresh.tauri.setSessionLeanTools).not.toHaveBeenCalled();
    fresh.state.resetChat();
    expect(fresh.state.sessionLeanTools(), 'an empty chat starts with every tool').toBe(false);
  });

  it('nowa rozmowa (bez sesji) trzyma tryby w stanie, nic nie zapisuje', async () => {
    const { mode, state, tauri } = setup(null);
    await mode.setAutonomous(true);
    expect(state.sessionAutonomous()).toBe(true);
    expect(state.sessionAgent()).toBe(true);
    expect(tauri.setSessionAutonomous).not.toHaveBeenCalled();
    expect(tauri.setSessionAgent).not.toHaveBeenCalled();
  });

  it('błąd zapisu trafia do paska błędu', async () => {
    const { mode, tauri, fail } = setup();
    tauri.setSessionReadOnly = () => Promise.reject('baza zajęta');
    await mode.setMode('read-only');
    expect(fail).toHaveBeenCalledWith('baza zajęta');
  });

  it('połączenie rozmowy: profile z ustawień, wybrany zapisany od razu i widoczny przed odświeżeniem listy', async () => {
    const { mode, state, tauri, fail } = setup();
    (tauri as unknown as { setSessionProfile: unknown }).setSessionProfile = vi.fn(() =>
      Promise.resolve(),
    );
    state.settings.set({
      agentEnabled: false,
      profiles: [
        {
          id: 'pc',
          name: 'Tabby · PC',
          apiBase: 'http://pc:5000/v1',
          apiKey: '',
          model: 'qwen',
          maxTokens: null,
          contextLength: null,
        },
        {
          id: 'lap',
          name: 'Laptop',
          apiBase: 'http://laptop:1234/v1',
          apiKey: '',
          model: '',
          maxTokens: null,
          contextLength: null,
        },
      ],
    } as unknown as AppSettings);
    state.sessionList.set([
      { id: 's1', title: 'x', createdAt: 0, updatedAt: 0, projectDir: null, profile: 'pc' },
    ]);
    expect(mode.profileItems()).toEqual([
      { id: 'pc', name: 'Tabby · PC', line: 'qwen · pc:5000' },
      { id: 'lap', name: 'Laptop', line: 'laptop:1234' },
    ]);
    expect(mode.profileId()).toBe('pc');
    await mode.pickProfile('lap');
    expect(tauri.setSessionProfile).toHaveBeenCalledWith('s1', 'lap');
    expect(mode.profileId()).toBe('lap');
    await mode.pickProfile(null);
    expect(mode.profileId()).toBeNull();
    expect(fail).not.toHaveBeenCalled();
  });

  it('nowa rozmowa (przed pierwszym pytaniem) nie pokazuje wyboru połączenia', () => {
    const { mode, state } = setup(null);
    state.settings.set({
      agentEnabled: false,
      profiles: [
        {
          id: 'pc',
          name: 'PC',
          apiBase: 'http://pc:5000/v1',
          apiKey: '',
          model: '',
          maxTokens: null,
          contextLength: null,
        },
      ],
    } as unknown as AppSettings);
    expect(mode.profileItems()).toEqual([]);
  });
});
