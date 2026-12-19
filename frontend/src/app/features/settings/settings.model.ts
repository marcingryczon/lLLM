import { profileSettings } from '../../core/profile';
import { computed, Injectable, signal } from '@angular/core';
import { TauriService } from '../../core/tauri.service';
import { ThemeService } from '../../core/theme.service';
import {
  AppSettings,
  Assistant,
  ConnectionProfile,
  ModelEfforts,
  PromptTemplate,
  SettingsPatch,
  ToolRule,
} from '../../core/types';
import { t } from '../../core/i18n/i18n';

/** A prompt name as typed after "/": no leading slash, spaces become dashes. */
export const promptName = (v: string) => v.trim().replace(/^\/+/, '').trim().replace(/\s+/g, '-');

/** "Low, medium high" → ['low', 'medium', 'high'] (commas or spaces, no duplicates). */
export function effortList(text: string): string[] {
  return [
    ...new Set(
      text
        .toLowerCase()
        .split(/[,\s]+/)
        .filter(Boolean),
    ),
  ];
}

/** The settings form edits a full copy of the backend settings. */
export type SettingsForm = AppSettings;

/**
 * Settings form state: loads from backend, exposes every field
 * as a signal, tracks save status. Persists via TauriService.
 */
@Injectable()
export class SettingsModel {
  readonly form = signal<SettingsForm | null>(null);
  readonly availableModels = signal<string[]>([]);
  readonly saved = signal(false);
  readonly error = signal<string | null>(null);
  readonly saving = signal(false);

  constructor(
    private readonly tauri?: TauriService,
    private readonly theme?: ThemeService,
  ) {}

  async load(): Promise<void> {
    if (!this.tauri) return;
    try {
      const s = (await this.tauri.getSettings()) as SettingsForm;
      this.form.set({ ...s, model: s.model ?? '' });
      this.availableModels.set(this.form()!.models ?? []);
      this.error.set(null);
      this.saved.set(false);
    } catch (e) {
      this.error.set(String(e));
    }
  }

  async refreshModels(): Promise<void> {
    if (!this.tauri) return;
    // Only the newest question answers: a list (or error) of the server used before is dropped.
    const asked = ++this.modelsAsked;
    try {
      const list = await this.tauri.refreshModels();
      if (asked === this.modelsAsked) this.availableModels.set(list);
    } catch (e) {
      if (asked === this.modelsAsked) this.error.set(String(e));
    }
  }
  private modelsAsked = 0;

  setApiBase(v: string): void {
    this.patch({ apiBase: v });
  }
  setApiKey(v: string): void {
    this.patch({ apiKey: v });
  }
  setModel(v: string): void {
    this.patch({ model: v });
  }
  /** Retrying a lost connection: every `ms` (0 = never, else 500–600000)… */
  setReconnectInterval(ms: number): void {
    const v = Math.floor(ms || 0);
    this.patch({ reconnectIntervalMs: v <= 0 ? 0 : Math.min(600_000, Math.max(500, v)) });
  }
  /** …for at most `s` seconds (0 = until it is back, at most a day). */
  setReconnectMax(s: number): void {
    this.patch({ reconnectMaxS: Math.min(86_400, Math.max(0, Math.floor(s || 0))) });
  }
  /** Optional TabbyAPI admin key (loading/unloading models); empty = none. */
  setAdminKey(v: string): void {
    this.patch({ adminKey: v.trim() });
  }

  /** Saved prompts for "/" in the composer. Names have no "/" and no spaces. */
  addPrompt(): void {
    this.patch({ prompts: [...this.prompts(), { name: '', text: '' }] });
  }
  updatePrompt(index: number, change: Partial<PromptTemplate>): void {
    const clean = change.name === undefined ? change : { ...change, name: promptName(change.name) };
    this.patch({ prompts: this.prompts().map((p, i) => (i === index ? { ...p, ...clean } : p)) });
  }
  removePrompt(index: number): void {
    this.patch({ prompts: this.prompts().filter((_, i) => i !== index) });
  }
  /** Own "Myślenie" levels per model name pattern; levels are typed as text ("low, medium"). */
  addModelEfforts(): void {
    this.patch({ modelEfforts: [...this.efforts(), { model: '', levels: [] }] });
  }
  updateModelEfforts(index: number, change: { model?: string; levels?: string }): void {
    const next = (e: ModelEfforts): ModelEfforts => ({
      model: change.model ?? e.model,
      levels: change.levels === undefined ? e.levels : effortList(change.levels),
    });
    this.patch({ modelEfforts: this.efforts().map((e, i) => (i === index ? next(e) : e)) });
  }
  removeModelEfforts(index: number): void {
    this.patch({ modelEfforts: this.efforts().filter((_, i) => i !== index) });
  }
  private efforts(): ModelEfforts[] {
    return this.form()?.modelEfforts ?? [];
  }

  /** "Sprawdź teraz" needs the server address saved — only that, without "Zapisano". */
  async saveUpdateUrl(): Promise<void> {
    const url = this.form()?.updateUrl;
    if (!this.tauri || url === undefined) return;
    try {
      const { updateUrl } = await this.tauri.saveSettings({ updateUrl: url.trim() });
      this.patch({ updateUrl }); // a cleared address comes back as the default one
    } catch (e) {
      this.error.set(String(e));
    }
  }

  /** Personas (Ustawienia → Asystenci); a new one gets its id when saved. */
  addAssistant(): void {
    this.patch({
      assistants: [...this.assistants(), { id: '', name: '', prompt: '', model: '', effort: '' }],
    });
  }
  updateAssistant(index: number, change: Partial<Assistant>): void {
    this.patch({
      assistants: this.assistants().map((a, i) => (i === index ? { ...a, ...change } : a)),
    });
  }
  /** Agent mode the assistant switches to; `undefined` = keep the session's. */
  setAssistantAgent(index: number, agent: boolean | undefined): void {
    this.patch({
      assistants: this.assistants().map((a, i) => {
        if (i !== index) return a;
        const { agent: _old, ...rest } = a;
        return agent === undefined ? rest : { ...rest, agent };
      }),
    });
  }
  /** "Mniej narzędzi" the assistant switches its chats to; `undefined` = keep the chat's. */
  setAssistantLean(index: number, lean: boolean | undefined): void {
    this.patch({
      assistants: this.assistants().map((a, i) => {
        if (i !== index) return a;
        const { leanTools: _old, ...rest } = a;
        return lean === undefined ? rest : { ...rest, leanTools: lean };
      }),
    });
  }
  /** Temperature of the assistant's answers; an empty field = the one from Generowanie. */
  setAssistantTemperature(index: number, text: string): void {
    const value = parseFloat(text.replace(',', '.'));
    this.patch({
      assistants: this.assistants().map((a, i) => {
        if (i !== index) return a;
        const { temperature: _old, ...rest } = a;
        return Number.isFinite(value)
          ? { ...rest, temperature: Math.min(2, Math.max(0, value)) }
          : rest;
      }),
    });
  }
  removeAssistant(index: number): void {
    this.patch({ assistants: this.assistants().filter((_, i) => i !== index) });
  }
  private assistants(): Assistant[] {
    return this.form()?.assistants ?? [];
  }

  private prompts(): PromptTemplate[] {
    return this.form()?.prompts ?? [];
  }
  setTemperature(v: number): void {
    this.patch({ temperature: v });
  }
  setTopP(v: number): void {
    this.patch({ topP: v });
  }
  setStream(v: boolean): void {
    this.patch({ stream: v });
  }
  setAgentEnabled(v: boolean): void {
    this.patch({ agentEnabled: v });
  }
  setWebSearch(v: boolean): void {
    this.patch({ webSearch: v });
  }
  setComputerUse(v: boolean): void {
    this.patch({ computerUse: v });
  }
  /** Program file names (e.g. keepass.exe), separated by commas or lines; lower case. */
  setComputerBlockedApps(text: string): void {
    this.patch({
      computerBlockedApps: text
        .split(/[,;\n]/)
        .map((l) => l.trim().toLowerCase())
        .filter(Boolean),
    });
  }
  /** Empty = DuckDuckGo. */
  setSearxngUrl(v: string): void {
    this.patch({ searxngUrl: v.trim() });
  }
  setSpeech(v: {
    speechUrl?: string;
    speechModel?: string;
    speechLanguage?: string;
    speechVoice?: string;
  }): void {
    this.patch(v);
  }
  setUpdateCheck(v: boolean): void {
    this.patch({ updateCheck: v });
  }
  setAutoCompact(v: boolean): void {
    this.patch({ autoCompact: v });
  }
  /** Folder with latest.json on the update server, or latest.json itself. */
  setUpdateUrl(v: string): void {
    this.patch({ updateUrl: v.trim() });
  }
  setMaxTokens(v: number): void {
    this.setLimits({ maxTokens: Math.max(0, Math.floor(v || 0)) });
  }
  setAutoTitle(v: boolean): void {
    this.patch({ autoTitle: v });
  }
  setNotifications(v: boolean): void {
    this.patch({ notifications: v });
  }
  setTray(v: boolean): void {
    this.patch({ tray: v });
  }
  setCloseToTray(v: boolean): void {
    this.patch({ closeToTray: v });
  }
  setQuickAskShortcut(v: string): void {
    this.patch({ quickAskShortcut: v });
  }
  setDbBackup(v: boolean): void {
    this.patch({ dbBackup: v });
  }
  /** "Jednorazowo" (only the button) or "Cyklicznie" (also on its own). */
  setBackupMode(v: 'once' | 'interval'): void {
    this.patch({ backupMode: v });
  }
  /** Hours between automatic copies, at least 1. */
  setBackupEveryHours(v: number): void {
    this.patch({ backupEveryHours: Math.max(1, Math.round(v || 0)) });
  }
  /** Folder for the ZIP copies; '' = backups next to the config. */
  setBackupDir(v: string): void {
    this.patch({ backupDir: v });
  }
  /** Copies kept (Ustawienia → Dane), at least 1. */
  setDbBackupKeep(v: number): void {
    this.patch({ dbBackupKeep: Math.max(1, Math.floor(v || 0)) });
  }
  setMinP(v: number): void {
    this.patch({ minP: Math.min(1, Math.max(0, v || 0)) });
  }
  setRepetitionPenalty(v: number): void {
    this.patch({ repetitionPenalty: v > 0 ? v : 1 });
  }
  /** Empty = random seed. */
  setSeed(text: string): void {
    const n = Number.parseInt(text.trim(), 10);
    this.patch({ seed: Number.isFinite(n) ? n : null });
  }

  /** Saved permissions (Uprawnienia): a new rule starts as "allow run_command". */
  addRule(): void {
    this.patch({
      toolRules: [...this.rules(), { action: 'allow', tool: 'run_command', pattern: '' }],
    });
  }
  updateRule(index: number, change: Partial<ToolRule>): void {
    this.patch({ toolRules: this.rules().map((r, i) => (i === index ? { ...r, ...change } : r)) });
  }
  removeRule(index: number): void {
    this.patch({ toolRules: this.rules().filter((_, i) => i !== index) });
  }
  private rules(): ToolRule[] {
    return this.form()?.toolRules ?? [];
  }
  setMaxAgentSteps(v: number): void {
    // Empty or 0 = no limit (the run ends when the model answers, or on Stop).
    this.patch({ maxAgentSteps: Math.min(200, Math.max(0, Math.floor(v || 0))) });
  }
  setContextLength(v: number): void {
    this.setLimits({ contextLength: Math.max(0, Math.floor(v || 0)) });
  }

  /** Reply length and context belong to the server: they also go into the active profile. */
  private setLimits(limits: { maxTokens?: number; contextLength?: number }): void {
    const active = this.activeProfile();
    const profiles = (this.form()?.profiles ?? []).map((p) =>
      p.name === active ? { ...p, ...limits } : p,
    );
    this.patch({ ...limits, profiles });
  }

  /** The saved profile the form's connection matches (same URL, key and model), if any. */
  readonly activeProfile = computed(() => {
    const f = this.form();
    if (!f) return null;
    return (
      (f.profiles ?? []).find(
        (p) => sameUrl(p.apiBase, f.apiBase) && p.apiKey === f.apiKey && p.model === f.model,
      )?.name ?? null
    );
  });
  setSystemPrompt(v: string): void {
    this.patch({ systemPrompt: v });
  }
  /** One directory per line; blank lines are ignored. */
  setAllowedDirs(text: string): void {
    this.patch({
      allowedDirs: text
        .split('\n')
        .map((l) => l.trim())
        .filter(Boolean),
    });
  }

  /** Saves the form's URL, key and model as a profile (same name = replaced) and persists. */
  async saveProfile(name: string): Promise<void> {
    const f = this.form();
    const n = name.trim();
    if (!f || !n) return;
    const profile: ConnectionProfile = {
      name: n,
      apiBase: f.apiBase,
      apiKey: f.apiKey,
      model: f.model,
      maxTokens: f.maxTokens,
      contextLength: f.contextLength,
    };
    const list = f.profiles ?? [];
    // Overwriting keeps the profile's id: the chats that run on it stay with it.
    const profiles = list.some((p) => p.name === n)
      ? list.map((p) => (p.name === n ? { ...profile, ...(p.id ? { id: p.id } : {}) } : p))
      : [...list, profile];
    this.patch({ profiles });
    await this.save();
  }

  /** Fills the form with a profile (saved with "Zapisz", like any other change). */
  applyProfile(p: ConnectionProfile): void {
    this.patch(profileSettings(p));
  }

  /**
   * Switches to a profile at once: saves only its address, key and model (other unsaved
   * edits stay in the form, waiting for "Zapisz") and returns the saved settings.
   */
  async switchProfile(p: ConnectionProfile): Promise<AppSettings | null> {
    if (!this.tauri) return null;
    try {
      const change = profileSettings(p);
      const saved = await this.tauri.saveSettings(change);
      this.form.update((f) => (f ? { ...f, ...change } : f));
      this.error.set(null);
      return saved;
    } catch (e) {
      this.error.set(String(e));
      return null;
    }
  }

  /**
   * Changes a saved profile in place and persists (mockup `Ustawienia v23`). Returns the reason
   * when refused (empty or taken name). Editing the active profile moves the connection with it.
   */
  async updateProfile(oldName: string, edited: ConnectionProfile): Promise<string | null> {
    const f = this.form();
    if (!f) return null;
    const name = edited.name.trim();
    if (!name) return t('settings.profile-name-empty');
    const list = f.profiles ?? [];
    if (name !== oldName && list.some((p) => p.name === name)) {
      return t('settings.profile-name-taken', { name });
    }
    const profile = { ...edited, name };
    const wasActive = this.activeProfile() === oldName;
    this.patch({ profiles: list.map((p) => (p.name === oldName ? profile : p)) });
    if (wasActive) this.patch(profileSettings(profile));
    await this.save();
    return null;
  }

  async removeProfile(name: string): Promise<void> {
    this.patch({ profiles: (this.form()?.profiles ?? []).filter((p) => p.name !== name) });
    await this.save();
  }

  async removeRecentModel(name: string): Promise<void> {
    this.patch({ recentModels: (this.form()?.recentModels ?? []).filter((m) => m !== name) });
    await this.save();
  }

  /** `system` or a language code; the component switches the interface at once. */
  setLanguage(v: string): void {
    this.patch({ language: v });
  }

  setTheme(v: string): void {
    this.patch({ theme: v });
    if (this.theme) this.theme.set(v === 'light' || v === 'system' ? v : 'dark');
  }

  async save(): Promise<void> {
    const s = this.form();
    if (!s) {
      this.error.set(t('settings.form-not-loaded'));
      return;
    }
    this.saving.set(true);
    this.saved.set(false);
    try {
      const next = await this.tauri!.saveSettings({ ...s } as SettingsPatch);
      const merged: SettingsForm = {
        ...next,
        model: (next as SettingsForm).model ?? s.model ?? '',
      };
      this.form.set(merged);
      const models = (merged.models ?? []).length ? merged.models : this.availableModels();
      this.availableModels.set(models);
      this.saved.set(true);
      this.error.set(null);
    } catch (e) {
      this.error.set(String(e));
    } finally {
      this.saving.set(false);
    }
  }

  private patch(p: SettingsPatch & { model?: string }): void {
    this.form.update((f) => (f ? { ...f, ...p } : f));
    this.saved.set(false);
  }
}

const sameUrl = (a: string, b: string) =>
  a.trim().replace(/\/+$/, '').toLowerCase() === b.trim().replace(/\/+$/, '').toLowerCase();

/** What switching to a profile changes; limits only when the profile has them (older ones do not). */
