import { expect, test } from 'vitest';
import { AppState } from './app-state';
import { AppSettings, Message } from './types';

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
