import {
  afterNextRender,
  Component,
  computed,
  effect,
  ElementRef,
  inject,
  OnDestroy,
  OnInit,
  signal,
  viewChild,
} from '@angular/core';
import { CommonModule } from '@angular/common';
import { AppState, SettingsSection } from '../../core/app-state';
import { ConnectionModel } from '../../core/connection.model';
import { UpdateModel } from '../../core/update.model';
import { MarkdownService } from '../../core/markdown.service';
import { SettingsModel } from './settings.model';
import type { Assistant, ConnectionProfile, ReleaseNotes } from '../../core/types';
import { Capabilities } from '../../core/capabilities';
import { TauriService } from '../../core/tauri.service';
import { WhatsNewDialogComponent } from '../../shared/ui/whats-new-dialog/whats-new-dialog.component';
import { ModelCheckModel } from './model-check.model';
import { ModelCheckComponent } from './model-check.component';
import { DataPanelComponent } from './data-panel.component';
import { McpComponent } from '../mcp/mcp.component';
import { KnowledgeComponent } from '../knowledge/knowledge.component';
import { SpeechService } from '../../core/speech';
import { TasksComponent } from '../tasks/tasks.component';
import { MemoryComponent } from '../memory/memory.component';
import { StatsComponent } from '../stats/stats.component';
import { focusReturn, trapTab } from '../../shared/ui/focus-trap';
import { I18nService, t } from '../../core/i18n/i18n';
import { LANGUAGES } from '../../core/i18n/languages';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { ConfirmDialogComponent } from '../../shared/ui/confirm-dialog/confirm-dialog.component';
import { modKey } from '../../core/platform';

const THEMES = ['dark', 'light', 'system'] as const;

const THEME_LABELS: Record<string, string> = {
  dark: 'settings.theme-dark',
  light: 'settings.theme-light',
  system: 'settings.theme-system',
};

/** Sections of the settings view (vertical tabs; one panel at a time, no page scroll). */
export const SETTINGS_TABS: readonly { id: SettingsSection; label: string; icon: string }[] = [
  {
    id: 'connection',
    label: 'settings.tab.connection',
    icon: 'M5 12.55a11 11 0 0 1 14.08 0M1.42 9a16 16 0 0 1 21.16 0M8.53 16.11a6 6 0 0 1 6.95 0M12 20h.01',
  },
  {
    id: 'generation',
    label: 'settings.tab.generation',
    icon: 'M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6',
  },
  {
    id: 'thinking',
    label: 'settings.tab.thinking',
    icon: 'M9 18h6M10 22h4M12 2a7 7 0 0 0-4 12.7c.6.5 1 1.3 1 2.3h6c0-1 .4-1.8 1-2.3A7 7 0 0 0 12 2z',
  },
  {
    id: 'agent',
    label: 'settings.tab.agent',
    icon: 'M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94z',
  },
  {
    id: 'permissions',
    label: 'settings.tab.permissions',
    icon: 'M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10zM9 12l2 2 4-4',
  },
  { id: 'mcp', label: 'settings.tab.mcp', icon: 'M12 22v-5M9 8V2M15 8V2M18 8v5a6 6 0 0 1-12 0V8z' },
  {
    id: 'memory',
    label: 'settings.tab.memory',
    icon: 'M12 5a3 3 0 1 0-6 .1 4 4 0 0 0-2.5 5.8 4 4 0 0 0 .6 6.6A4 4 0 1 0 12 18zM12 5a3 3 0 1 1 6 .1 4 4 0 0 1 2.5 5.8 4 4 0 0 1-.6 6.6A4 4 0 1 1 12 18zM12 5v13',
  },
  {
    id: 'knowledge',
    label: 'settings.tab.knowledge',
    icon: 'M4 19.5A2.5 2.5 0 0 1 6.5 17H20M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z',
  },
  {
    id: 'tasks',
    label: 'settings.tab.tasks',
    icon: 'M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 6v6l4 2',
  },
  { id: 'prompts', label: 'settings.tab.prompts', icon: 'M4 17l6-6-6-6M12 19h8' },
  {
    id: 'assistants',
    label: 'settings.tab.assistants',
    icon: 'M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2M9 3a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM22 21v-2a4 4 0 0 0-3-3.87M16 3.13a4 4 0 0 1 0 7.75',
  },
  { id: 'interface', label: 'settings.tab.interface', icon: 'M12 3a9 9 0 1 0 9 9 7 7 0 0 1-9-9z' },
  {
    id: 'speech',
    label: 'settings.tab.speech',
    icon: 'M11 5 6 9H2v6h4l5 4zM15.5 8.5a5 5 0 0 1 0 7M19 5a10 10 0 0 1 0 14',
  },
  {
    id: 'stats',
    label: 'settings.tab.stats',
    icon: 'M3 3v16a2 2 0 0 0 2 2h16M18 17V9M13 17V5M8 17v-3',
  },
  {
    id: 'data',
    label: 'settings.tab.data',
    icon: 'M3 5a9 3 0 1 0 18 0a9 3 0 1 0-18 0M3 5v14a9 3 0 0 0 18 0V5M3 12a9 3 0 0 0 18 0',
  },
  // Aktualizacje always last.
  {
    id: 'updates',
    label: 'settings.tab.updates',
    icon: 'M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3',
  },
];
export type SettingsTab = SettingsSection;
/** Sections with their own saving (no "Zapisz" footer of the settings form). */
const OWN_SAVE: readonly SettingsSection[] = ['mcp', 'memory', 'knowledge', 'tasks', 'stats'];

@Component({
  selector: 'app-settings',
  imports: [
    CommonModule,
    WhatsNewDialogComponent,
    DataPanelComponent,
    ModelCheckComponent,
    McpComponent,
    KnowledgeComponent,
    TasksComponent,
    MemoryComponent,
    StatsComponent,
    ConfirmDialogComponent,
    TranslatePipe,
  ],
  templateUrl: './settings.component.html',
  styleUrl: './settings.component.scss',
  host: { '[class.mac]': 'mac' },
})
export class SettingsComponent implements OnInit, OnDestroy {
  readonly settings = inject(SettingsModel);
  readonly connection = inject(ConnectionModel);
  readonly update = inject(UpdateModel);
  private readonly markdown = inject(MarkdownService);
  /** Notes of the available version, rendered like the "Co nowego" dialog. */
  readonly updateNotesHtml = computed(() => {
    const notes = this.update.available()?.notes?.trim();
    return notes ? this.markdown.render(notes) : null;
  });
  private readonly state = inject(AppState);
  readonly showKey = signal(false);
  readonly mac = modKey() === 'Cmd';
  readonly themes = THEMES;
  private readonly tauri = inject(TauriService);
  private readonly capabilities = new Capabilities(this.tauri);
  /** „Sprawdź model” (Ustawienia → Połączenie). */
  readonly modelCheck = new ModelCheckModel(this.tauri, this.state);
  /** "Myślenie" levels of the assistant's model, with the lists being edited (its saved one stays on the list). */
  assistantEfforts(a: Assistant): string[] {
    const described = this.capabilities.of(a.model.trim() || this.state.model(), {
      lists: this.settings.form()?.modelEfforts ?? [],
    });
    const levels = described?.thinking.levels ?? [];
    return !a.effort || levels.includes(a.effort) ? levels : [...levels, a.effort];
  }

  /** Agent mode an assistant switches to (undefined = keep the session's). */
  /** The assistant's tools: as in the chat (`''`), all, or fewer. */
  setAssistantTools(index: number, value: string): void {
    this.settings.setAssistantLean(index, value === '' ? undefined : value === 'lean');
  }

  readonly agentModes: { label: string; value: boolean | undefined }[] = [
    { label: 'settings.agent-default', value: undefined },
    { label: 'settings.agent-on', value: true },
    { label: 'settings.agent-off', value: false },
  ];
  readonly themeLabels = THEME_LABELS;
  readonly i18n = inject(I18nService);
  /** Voices for reading aloud that work without the internet. */
  readonly voices = inject(SpeechService).voices;
  readonly languages = LANGUAGES;
  /** Name of the language "system" resolves to, in that language („Systemowy (Polski)”). */
  readonly systemLanguageName = computed(
    () => LANGUAGES.find((l) => l.code === this.i18n.systemLanguage())?.name ?? 'English',
  );

  /** The interface switches at once; the choice is saved with „Zapisz” like the theme. */
  setLanguage(v: string): void {
    this.settings.setLanguage(v);
    this.i18n.use(v).catch(() => {});
  }
  readonly tabs = SETTINGS_TABS;
  /** The section on screen (`AppState.settingsSection`; the window is open while this view exists). */
  readonly tab = computed<SettingsTab>(() => this.state.settingsSection() ?? 'connection');
  /** The form's "Zapisz" footer (sections that save themselves have their own). */
  /** Name of the open section, shown in the bar above it (mockup v19). */
  readonly tabLabel = computed(() =>
    t(this.tabs.find((tab) => tab.id === this.tab())?.label ?? ''),
  );
  readonly formFooter = computed(() => !OWN_SAVE.includes(this.tab()));
  private readonly dialog = viewChild<ElementRef<HTMLElement>>('dialog');
  private readonly returnFocus = focusReturn();
  /** On open, focus goes to the section's tab (the window itself until it renders). */
  private readonly firstFocus = afterNextRender(() =>
    (document.getElementById(`tab-${this.tab()}`) ?? this.dialog()?.nativeElement)?.focus(),
  );
  /** Tool names suggested in the rule editor. */
  readonly ruleTools = [
    'run_command',
    'start_process',
    'write_file',
    'edit_file',
    'read_file',
    'list_directory',
    'search_files',
    'git_commit',
    'git_*',
    'mcp__*',
  ];

  /** Notes of every version (built-in changelog), loaded when the Aktualizacje tab opens. */
  readonly history = signal<ReleaseNotes[]>([]);
  /** The installed version's notes, shown in the tab when no update is available. */
  readonly currentNotesHtml = computed(() => {
    const v = this.update.currentVersion();
    const notes = this.history().find((n) => n.version === v)?.notes;
    return notes ? this.markdown.render(notes) : null;
  });
  /** "Wszystkie wersje…": the whole history as HTML (null = closed). */
  readonly historyHtml = signal<string | null>(null);

  private async loadHistory(): Promise<void> {
    try {
      this.history.set(await this.update.history());
    } catch (e) {
      this.settings.error.set(String(e));
    }
  }

  showHistory(): void {
    const md = this.history()
      .map((n) => `### ${n.version}\n\n${n.notes}`)
      .join('\n\n');
    this.historyHtml.set(this.markdown.render(md || t('settings.no-notes')));
  }

  /** Tool list of a rule open: which rule and where (fixed position — the rules list scrolls). */
  readonly ruleMenu = signal<{ index: number; top: number; left: number; width: number } | null>(
    null,
  );

  toggleRuleMenu(index: number, event: Event): void {
    if (this.ruleMenu()?.index === index) return this.ruleMenu.set(null);
    const box = (
      (event.currentTarget as HTMLElement).parentElement as HTMLElement
    ).getBoundingClientRect();
    this.ruleMenu.set({
      index,
      top: box.bottom + 4,
      left: box.left,
      width: Math.max(box.width, 180),
    });
  }

  pickRuleTool(index: number, tool: string): void {
    this.settings.updateRule(index, { tool });
    this.ruleMenu.set(null);
  }

  /** The server address is read from the saved settings, so save first. */
  async checkUpdate(): Promise<void> {
    await this.settings.saveUpdateUrl();
    await this.update.check();
  }

  selectTab(id: SettingsTab): void {
    this.state.openSettings(id);
  }

  close(): void {
    this.state.closeSettings();
  }

  /** Esc closes the window, Tab stays inside it — unless a dialog inside it (e.g. a confirmation) is open. */
  onDialogKey(event: KeyboardEvent): void {
    const root = this.dialog()?.nativeElement;
    if (!root || (event.target as HTMLElement).closest('[role=dialog]') !== root) return;
    if (event.key === 'Escape') {
      event.stopPropagation();
      this.close();
    } else {
      trapTab(event, root);
    }
  }

  ngOnDestroy(): void {
    this.returnFocus.restore();
    // Sections that save on their own (MCP above all) change what the chat offers: the app takes
    // the saved settings again, so a server added or switched off is seen at once.
    this.tauri
      .getSettings()
      .then((saved) => this.state.setSettings(saved))
      .catch(() => {});
  }

  /** Arrow keys / Home / End move between tabs (WAI-ARIA tabs pattern). */
  onTabKey(event: KeyboardEvent): void {
    const ids = SETTINGS_TABS.map((t) => t.id);
    const i = ids.indexOf(this.tab());
    const next =
      event.key === 'ArrowDown' || event.key === 'ArrowRight'
        ? (i + 1) % ids.length
        : event.key === 'ArrowUp' || event.key === 'ArrowLeft'
          ? (i - 1 + ids.length) % ids.length
          : event.key === 'Home'
            ? 0
            : event.key === 'End'
              ? ids.length - 1
              : -1;
    if (next < 0) return;
    event.preventDefault();
    this.state.openSettings(ids[next]);
    // focus follows the selection once the button state has rendered
    setTimeout(() => document.getElementById(`tab-${ids[next]}`)?.focus());
  }

  /** The saved profile the form matches (same URL, key and model), if any. */
  readonly activeProfile = this.settings.activeProfile;
  /** "Zapisz jako profil" open: the name being typed. */
  readonly profileName = signal<string | null>(null);
  /** The model list (server models + recently used) is open. */
  readonly modelMenu = signal(false);

  async saveProfile(): Promise<void> {
    const name = this.profileName()?.trim();
    if (!name) return;
    await this.settings.saveProfile(name);
    this.profileName.set(null);
  }

  /** The saved connection being edited under the chips (mockup `Ustawienia v23`). */
  readonly editingProfile = signal<{ oldName: string; draft: ConnectionProfile } | null>(null);
  /** Why "Zapisz zmiany" was refused (empty or taken name). */
  readonly profileError = signal<string | null>(null);
  /** The profile whose ✕ asks for confirmation. */
  readonly removingProfile = signal<string | null>(null);

  editProfile(p: ConnectionProfile): void {
    this.editingProfile.set({ oldName: p.name, draft: { ...p } });
    this.profileError.set(null);
    setTimeout(() => document.getElementById('profile-edit-name')?.focus());
  }

  /** A limit typed in a profile's edit box: empty = keep the current value when switching. */
  limitValue(text: string): number | null {
    return text.trim() === '' ? null : Math.max(0, Math.floor(Number(text) || 0));
  }

  editDraft(change: Partial<ConnectionProfile>): void {
    this.editingProfile.update((e) => (e ? { ...e, draft: { ...e.draft, ...change } } : e));
  }

  async saveProfileEdit(): Promise<void> {
    const e = this.editingProfile();
    if (!e) return;
    const refused = await this.settings.updateProfile(e.oldName, e.draft);
    this.profileError.set(refused);
    if (!refused) this.closeProfileEdit(e.draft.name.trim());
  }

  /** Closes the edit box; focus goes back to the profile's pencil. */
  closeProfileEdit(name = this.editingProfile()?.oldName): void {
    this.editingProfile.set(null);
    this.profileError.set(null);
    setTimeout(() =>
      Array.from(document.querySelectorAll<HTMLElement>('.profile-edit'))
        .find((b) => b.dataset['profile'] === name)
        ?.focus(),
    );
  }

  async confirmRemoveProfile(): Promise<void> {
    const name = this.removingProfile();
    this.removingProfile.set(null);
    if (!name) return;
    if (this.editingProfile()?.oldName === name) this.editingProfile.set(null);
    await this.settings.removeProfile(name);
    setTimeout(() => document.querySelector<HTMLElement>('.profiles button')?.focus());
  }

  /** A profile chip switches the app to that server at once (saved, no "Zapisz" needed). */
  async switchProfile(p: ConnectionProfile): Promise<void> {
    const saved = await this.settings.switchProfile(p);
    if (!saved) return;
    this.state.setSettings(saved);
    this.settings.availableModels.set([]);
    this.settings.refreshModels().catch(() => {});
  }

  pickModel(name: string): void {
    this.settings.setModel(name);
    this.modelMenu.set(false);
  }

  /** Model list: from the latest backend refresh, otherwise from the form. */
  readonly modelOptions = computed(() => {
    const fromRefresh = this.settings.availableModels();
    if (fromRefresh.length > 0) return fromRefresh;
    return this.settings.form()?.models ?? [];
  });

  constructor() {
    effect(() => {
      if (this.tab() === 'updates' && this.history().length === 0) void this.loadHistory();
    });
    // The model chosen in the form is lifted into the global state
    // (chat sends it with every request).
    effect(() => {
      this.state.setModel(this.settings.form()?.model ?? '');
    });
    // Saved settings become the app's settings (e.g. the chat reads agentEnabled).
    effect(() => {
      const form = this.settings.form();
      if (this.settings.saved() && form) this.state.setSettings(form);
    });
  }

  /** Tests the values currently in the form (also before saving them). */
  async testConnection(): Promise<void> {
    const f = this.settings.form();
    if (!f) return;
    const result = await this.connection.check({ apiBase: f.apiBase, apiKey: f.apiKey });
    if (result.ok && result.models.length > 0) {
      this.settings.availableModels.set(result.models);
    }
  }

  ngOnInit(): void {
    this.settings.load().catch(() => {});
    this.settings.refreshModels().catch(() => {});
    this.update.loadVersion().catch(() => {});
  }
}
