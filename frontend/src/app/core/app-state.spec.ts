import { describe, expect, test } from 'vitest';
import {
  AppState,
  createRootState,
  MAX_PANES,
  MIN_PANE,
  SIDEBAR_MAX,
  SIDEBAR_MIN,
  SIDEBAR_WIDTH,
} from './app-state';
import { AppSettings, Message, Session } from './types';

function msg(content: string): Message {
  return {
    id: 1,
    role: 'assistant',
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
  };
}

const settings: AppSettings = {
  apiBase: 'http://localhost:5000/v1',
  apiKey: '',
  models: [],
  temperature: 0.7,
  topP: 0.9,
  stream: true,
  agentEnabled: false,
  theme: 'dark',
  language: 'system',
  model: '',
  mcpServers: [],
  maxTokens: 4096,
  contextLength: 0,
  maxAgentSteps: 8,
  autoTitle: true,
  notifications: true,
  tray: true,
  closeToTray: false,
  quickAskShortcut: 'Ctrl+Alt+Q',
  dbBackup: true,
  dbBackupKeep: 7,
  backupMode: 'interval',
  backupEveryHours: 24,
  backupDir: '',
  toolRules: [],
  adminKey: '',
  minP: 0,
  repetitionPenalty: 1,
  webSearch: false,
  searxngUrl: '',
  speechUrl: '',
  speechModel: '',
  speechLanguage: '',
  speechVoice: '',
  computerUse: false,
  computerBlockedApps: [],
  updateCheck: true,
  updateUrl: '',
  memoryEnabled: true,
  mcpOnDemand: true,
  autoCompact: true,
  profiles: [],
  recentModels: [],
  modelChecks: [],
  prompts: [],
  assistants: [],
  reasoningEffort: '',
  modelEfforts: [],
  reconnectIntervalMs: 5000,
  reconnectMaxS: 300,
  seed: null,
  systemPrompt: '',
  allowedDirs: [],
};

test('start pusty', () => {
  const st = new AppState();
  expect(st.sessionId()).toBeNull();
  expect(st.model()).toBe('');
  expect(st.messages()).toEqual([]);
  expect(st.error()).toBeNull();
  expect(st.settings()).toBeUndefined();
});

test('wartości są sygnałami (wymiagane przez zoneless CD)', () => {
  const st = new AppState();
  expect(typeof st.sessionId.asReadonly).toBe('function');
  expect(typeof st.model.asReadonly).toBe('function');
  expect(typeof st.messages.asReadonly).toBe('function');
  expect(typeof st.error.asReadonly).toBe('function');
  expect(typeof st.settings.asReadonly).toBe('function');
});

test('setSessionId ustawia sesję', () => {
  const st = new AppState();
  st.setSessionId('s1');
  expect(st.sessionId()).toBe('s1');
});

test('setModel ustawia model', () => {
  const st = new AppState();
  st.setModel('gemma-4-12b');
  expect(st.model()).toBe('gemma-4-12b');
});

test('setMessages podmienia historię i czyści błąd', () => {
  const st = new AppState();
  st.setError('err');
  st.setMessages([msg('a'), msg('b')]);
  expect(st.messages().map((m) => m.content)).toEqual(['a', 'b']);
  expect(st.error()).toBeNull();
});

test('setError ustawia błąd', () => {
  const st = new AppState();
  st.setError('awaria');
  expect(st.error()).toBe('awaria');
});

test('setSettings ustawia settings', () => {
  const st = new AppState();
  st.setSettings(settings);
  expect(st.settings()).toBe(settings);
});
test('okno Ustawień: openSettings otwiera sekcję (domyślnie Połączenie), closeSettings zamyka', () => {
  const state = new AppState();
  expect(state.settingsSection()).toBeNull();
  state.openSettings();
  expect(state.settingsSection()).toBe('connection');
  state.openSettings('updates');
  expect(state.settingsSection()).toBe('updates');
  state.closeSettings();
  expect(state.settingsSection()).toBeNull();
});

test('szybkie pytanie: askQuick zamyka okna, czyści czat i zostawia pytanie dla czatu', () => {
  const state = new AppState();
  state.setSessionId('s1');
  state.setMessages([{ id: 1, role: 'user', content: 'x' } as never]);
  state.openSettings();
  state.openSearch();
  state.askQuick('  Ile to 2+2?  ');
  expect(state.settingsSection()).toBeNull();
  expect(state.searchOpen()).toBe(false);
  expect(state.sessionId()).toBeNull();
  expect(state.messages()).toEqual([]);
  expect(state.quickAsk()?.text).toBe('Ile to 2+2?');
  state.askQuick('   ');
  expect(state.quickAsk()?.text, 'an empty question is ignored').toBe('Ile to 2+2?');
});

test('nowa rozmowa nie ma folderów poprzedniej, także dodatkowych', () => {
  const state = new AppState();
  state.setFolders(['D:/repo', 'D:/other']);
  state.resetChat();
  expect(state.folders()).toEqual([]);
});

test('wyłączone serwery MCP: nowa rozmowa dostaje ostatni wybór, otwarta swój własny', () => {
  localStorage.removeItem('lllm.mcpOff');
  const state = new AppState();
  expect(state.sessionMcpOff(), 'nothing chosen yet: every server on').toEqual([]);
  state.setMcpOff(['a', 'b']);
  expect(state.sessionMcpOff()).toEqual(['a', 'b']);
  state.openSession({
    id: 's1',
    title: 't',
    createdAt: 1,
    updatedAt: 1,
    projectDir: null,
  } as Session);
  expect(state.sessionMcpOff(), 'an older chat keeps all servers on').toEqual([]);
  state.openSession({ id: 's2', mcpOff: ['c'] } as Session);
  expect(state.sessionMcpOff()).toEqual(['c']);
  state.resetChat();
  expect(state.sessionMcpOff(), 'a new chat starts from the last choice').toEqual(['a', 'b']);
  expect(new AppState().sessionMcpOff(), 'remembered after a restart').toEqual(['a', 'b']);
  localStorage.removeItem('lllm.mcpOff');
});

test('nowa rozmowa nie przejmuje trybów poprzedniej: autonomiczny wymaga osobnego potwierdzenia', () => {
  const modes = (s: AppState) => [
    s.sessionId(),
    s.sessionAutonomous(),
    s.sessionReadOnly(),
    s.sessionAgent(),
    s.sessionAssistant(),
  ];
  const starts: Record<string, (s: AppState) => void> = {
    'Ctrl+N': (s) => s.resetChat(),
    'szybkie pytanie': (s) => s.askQuick('Ile to 2+2?'),
    'usunięcie otwartej rozmowy': (s) => s.forgetSession('s1'),
  };
  for (const [name, start] of Object.entries(starts)) {
    const state = new AppState();
    state.setSessionId('s1');
    state.project.set('D:/repo');
    state.sessionAutonomous.set(true);
    state.sessionReadOnly.set(true);
    state.sessionAgent.set(true);
    state.sessionAssistant.set('a1');
    start(state);
    expect(modes(state), name).toEqual([null, false, false, null, null]);
    expect(state.project(), 'a new chat starts without the project of the one before').toBeNull();
  }
});

describe('obszar roboczy: kilka rozmów obok siebie', () => {
  const s = (id: string, model = 'm-' + id): Session => ({
    id,
    title: id,
    createdAt: 1,
    updatedAt: 1,
    projectDir: null,
    model,
  });

  test('stan rozmowy (sesja, model, tryby) idzie za aktywnym panelem; ustawienia są wspólne', () => {
    const root = createRootState();
    root.openSession(s('a'));
    expect(root.panes().length).toBe(1);
    root.openBeside(s('b'));
    expect(root.panes().length).toBe(2);
    expect(root.sessionId()).toBe('b');
    expect(root.model()).toBe('m-b');
    root.focusPane(0);
    expect(root.sessionId()).toBe('a');
    expect(root.model()).toBe('m-a');
    root.setSettings({ model: 'x' } as AppSettings);
    expect(root.panes()[1].settings()?.model, 'settings are shared').toBe('x');
    expect(root.panes()[1].sessionId()).toBe('b');
  });

  test('odpowiedzi w toku są wspólne dla paneli: lista sesji widzi pracujące rozmowy z każdego', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.panes()[0].setReplying('a', true);
    root.panes()[1].setReplying('b', true);
    expect([...root.replying()].sort()).toEqual(['a', 'b']);
    root.panes()[0].setReplying('a', false);
    expect([...root.replying()]).toEqual(['b']);
  });

  test('rozmowa otwarta już w innym panelu tylko go aktywuje (także z listy sesji)', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.openBeside(s('a'));
    expect(root.panes().length).toBe(2);
    expect(root.focusedIndex()).toBe(0);
    root.focusPane(1);
    root.openSession(s('a'), 7);
    expect(root.focusedIndex()).toBe(0);
    expect(root.panes()[0].focusMessage()).toEqual({ sessionId: 'a', messageId: 7 });
    expect(root.panes()[1].sessionId(), 'the other pane keeps its chat').toBe('b');
  });

  test(`najwyżej ${MAX_PANES} panele; kolejna rozmowa „obok” otwiera się w aktywnym`, () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.openBeside(s('c'));
    root.openBeside(s('d'));
    root.openBeside(s('e'));
    expect(root.panes().map((p) => p.sessionId())).toEqual(['a', 'b', 'c', 'e']);
  });

  test('„Otwórz obok”: najpierw połowy, potem wąski panel dzieli się na ćwiartki', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.openBeside(s('c'));
    const [a, b, c] = root.panes();
    expect(root.paneRects().get(a)).toEqual({ x: 0, y: 0, w: 0.5, h: 1 });
    expect(root.paneRects().get(b)).toEqual({ x: 0.5, y: 0, w: 0.5, h: 0.5 });
    expect(root.paneRects().get(c)).toEqual({ x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
    expect(root.focusedPane()).toBe(c);
  });

  test('upuszczenie rozmowy na krawędź panelu dzieli go na pół; na środek otwiera w nim', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openAt(s('b'), 0, 'left');
    expect(root.panes().map((p) => p.sessionId())).toEqual(['b', 'a']);
    expect(root.sessionId()).toBe('b');
    root.openAt(s('c'), 1, 'top');
    const pane = (id: string) => root.panes().find((p) => p.sessionId() === id)!;
    const [a, c] = [pane('a'), pane('c')];
    expect(root.paneRects().get(c)).toEqual({ x: 0.5, y: 0, w: 0.5, h: 0.5 });
    expect(root.paneRects().get(a)).toEqual({ x: 0.5, y: 0.5, w: 0.5, h: 0.5 });
    root.openAt(s('d'), 0, 'center');
    expect(root.panes().map((p) => p.sessionId())).toEqual(['d', 'c', 'a']);
    expect(root.focusedIndex()).toBe(0);
    root.openAt(s('a'), 0, 'right');
    expect(root.panes().length, 'an open session only gets focus').toBe(3);
    expect(root.sessionId()).toBe('a');
  });

  test('pełne okno: upuszczenie na krawędź otwiera rozmowę w tym panelu', () => {
    const root = createRootState();
    root.openSession(s('a'));
    for (const id of ['b', 'c', 'd']) root.openBeside(s(id));
    root.openAt(s('e'), 0, 'left');
    expect(root.panes().map((p) => p.sessionId())).toEqual(['e', 'b', 'c', 'd']);
  });

  test('nowy panel stoi obok aktywnego; zamknięcie oddaje fokus sąsiadowi i jego miejsce', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.focusPane(0);
    root.openBeside(s('c'));
    expect(root.panes().map((p) => p.sessionId())).toEqual(['a', 'c', 'b']);
    root.closePane(1);
    expect(root.panes().map((p) => p.sessionId())).toEqual(['a', 'b']);
    expect(root.focusedIndex()).toBe(0);
    expect(root.paneRects().get(root.panes()[0])).toEqual({ x: 0, y: 0, w: 0.5, h: 1 });
    root.closePane(0);
    root.closePane(0);
    expect(root.panes().length, 'the last pane stays').toBe(1);
    expect(root.sessionId()).toBe('b');
  });

  test('przesuwanie separatora zmienia proporcje obu stron, z minimalnym udziałem', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.openBeside(s('c'));
    root.moveSplit('', 0.1);
    expect(root.separators()[0].ratio).toBeCloseTo(0.6);
    root.moveSplit('', 1);
    expect(root.separators()[0].ratio).toBeCloseTo(1 - MIN_PANE);
    root.moveSplit('b', -1);
    expect(root.separators()[1].ratio).toBeCloseTo(MIN_PANE);
  });

  test('usunięta rozmowa znika z każdego panelu', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.forgetSession('a');
    expect(root.panes().map((p) => p.sessionId())).toEqual([null, 'b']);
  });
});

test('szerokość listy sesji: 220–520 px, zapamiętana; reset przywraca 300 px (makieta v20)', () => {
  localStorage.removeItem('lllm.sidebarWidth');
  const state = new AppState();
  expect(state.sidebarWidth()).toBe(SIDEBAR_WIDTH);
  state.setSidebarWidth(410.6);
  expect(state.sidebarWidth()).toBe(411);
  expect(new AppState().sidebarWidth()).toBe(411);
  state.setSidebarWidth(50);
  expect(state.sidebarWidth()).toBe(SIDEBAR_MIN);
  state.setSidebarWidth(5000);
  expect(state.sidebarWidth()).toBe(SIDEBAR_MAX);
  state.resetSidebarWidth();
  expect(state.sidebarWidth()).toBe(300);
  localStorage.setItem('lllm.sidebarWidth', 'zepsute');
  expect(new AppState().sidebarWidth()).toBe(300);
  localStorage.removeItem('lllm.sidebarWidth');
});
