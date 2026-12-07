import { describe, expect, test } from 'vitest';
import { AppState, createRootState, MAX_PANES, MIN_PANE } from './app-state';
import { AppSettings, Message, Session } from './types';

function msg(content: string): Message {
  return { id: 1, role: 'assistant', content, toolCalls: null, toolCallId: null, toolName: null, isError: 0, timestamp: 0, cancelled: false, reasoning: null, reasoningMs: null, model: null, attachments: [], stats: null, checkpoint: null };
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
  updateCheck: true,
  updateUrl: '',
  memoryEnabled: true,
  autoCompact: true,
  profiles: [],
  recentModels: [],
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
  expect(st.messages().map(m => m.content)).toEqual(['a', 'b']);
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

describe('obszar roboczy: kilka rozmów obok siebie', () => {
  const s = (id: string, model = 'm-' + id): Session => ({ id, title: id, createdAt: 1, updatedAt: 1, projectDir: null, model });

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
    expect(root.panes().map(p => p.sessionId())).toEqual(['a', 'b', 'd']);
  });

  test('nowy panel stoi obok aktywnego; zamknięcie oddaje fokus sąsiadowi i dzieli miejsce', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.focusPane(0);
    root.openBeside(s('c'));
    expect(root.panes().map(p => p.sessionId())).toEqual(['a', 'c', 'b']);
    expect(root.paneSizes().reduce((x, y) => x + y, 0)).toBeCloseTo(1);
    root.closePane(1);
    expect(root.panes().map(p => p.sessionId())).toEqual(['a', 'b']);
    expect(root.focusedIndex()).toBe(0);
    expect(root.paneSizes()).toEqual([0.5, 0.5]);
    root.closePane(0);
    root.closePane(0);
    expect(root.panes().length, 'the last pane stays').toBe(1);
    expect(root.sessionId()).toBe('b');
  });

  test('przesuwanie separatora zmienia proporcje sąsiadów, z minimalną szerokością', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.resizePanes(0, 0.1);
    expect(root.paneSizes()[0]).toBeCloseTo(0.6);
    root.resizePanes(0, 1);
    expect(root.paneSizes()[0]).toBeCloseTo(1 - MIN_PANE);
    expect(root.paneSizes()[1]).toBeCloseTo(MIN_PANE);
  });

  test('usunięta rozmowa znika z każdego panelu', () => {
    const root = createRootState();
    root.openSession(s('a'));
    root.openBeside(s('b'));
    root.forgetSession('a');
    expect(root.panes().map(p => p.sessionId())).toEqual([null, 'b']);
  });
});
