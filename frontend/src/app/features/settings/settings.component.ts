import { Component, computed, effect, inject, OnInit, signal } from '@angular/core';
import { CommonModule } from '@angular/common';
import { ActivatedRoute } from '@angular/router';
import { AppState } from '../../core/app-state';
import { ConnectionModel } from '../../core/connection.model';
import { UpdateModel } from '../../core/update.model';
import { MarkdownService } from '../../core/markdown.service';
import { SettingsModel } from './settings.model';
import type { ConnectionProfile, ReleaseNotes } from '../../core/types';
import { WhatsNewDialogComponent } from '../../shared/ui/whats-new-dialog/whats-new-dialog.component';

const THEMES = ['dark', 'light', 'system'] as const;

const sameUrl = (a: string, b: string) =>
  a.trim().replace(/\/+$/, '').toLowerCase() === b.trim().replace(/\/+$/, '').toLowerCase();
const THEME_LABELS: Record<string, string> = { dark: 'Ciemny', light: 'Jasny', system: 'System' };

/** Sections of the settings view (vertical tabs; one panel at a time, no page scroll). */
export const SETTINGS_TABS = [
  { id: 'connection', label: 'Połączenie', icon: 'M5 12.55a11 11 0 0 1 14.08 0M1.42 9a16 16 0 0 1 21.16 0M8.53 16.11a6 6 0 0 1 6.95 0M12 20h.01' },
  { id: 'generation', label: 'Generowanie', icon: 'M4 21v-7M4 10V3M12 21v-9M12 8V3M20 21v-5M20 12V3M1 14h6M9 8h6M17 16h6' },
  { id: 'agent', label: 'Agent', icon: 'M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94z' },
  { id: 'permissions', label: 'Uprawnienia', icon: 'M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10zM9 12l2 2 4-4' },
  { id: 'prompts', label: 'Prompty', icon: 'M4 17l6-6-6-6M12 19h8' },
  { id: 'assistants', label: 'Asystenci', icon: 'M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2M9 3a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM22 21v-2a4 4 0 0 0-3-3.87M16 3.13a4 4 0 0 1 0 7.75' },
  { id: 'thinking', label: 'Myślenie', icon: 'M9 18h6M10 22h4M12 2a7 7 0 0 0-4 12.7c.6.5 1 1.3 1 2.3h6c0-1 .4-1.8 1-2.3A7 7 0 0 0 12 2z' },
  { id: 'interface', label: 'Interfejs', icon: 'M12 3a9 9 0 1 0 9 9 7 7 0 0 1-9-9z' },
  { id: 'updates', label: 'Aktualizacje', icon: 'M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3' },
] as const;
export type SettingsTab = (typeof SETTINGS_TABS)[number]['id'];

/** `?tab=updates` opens that section (e.g. from the title bar update chip). */
function initialTab(route: ActivatedRoute | null): SettingsTab {
  const t = route?.snapshot.queryParamMap.get('tab');
  return SETTINGS_TABS.find(x => x.id === t)?.id ?? 'connection';
}

@Component({
  selector: 'app-settings',
  imports: [CommonModule, WhatsNewDialogComponent],
  templateUrl: './settings.component.html',
  styleUrl: './settings.component.scss',
})
export class SettingsComponent implements OnInit {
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
  readonly themes = THEMES;
  /** Agent mode an assistant switches to (undefined = keep the session's). */
  readonly agentModes: { label: string; value: boolean | undefined }[] = [
    { label: 'domyślnie', value: undefined },
    { label: 'wł.', value: true },
    { label: 'wył.', value: false },
  ];
  readonly themeLabels = THEME_LABELS;
  readonly tabs = SETTINGS_TABS;
  readonly tab = signal<SettingsTab>(initialTab(inject(ActivatedRoute, { optional: true })));
  /** Tool names suggested in the rule editor. */
  readonly ruleTools = ['run_command', 'start_process', 'write_file', 'edit_file', 'read_file', 'list_directory', 'search_files', 'git_commit', 'git_*', 'mcp__*'];

  /** Notes of every version (built-in changelog), loaded when the Aktualizacje tab opens. */
  readonly history = signal<ReleaseNotes[]>([]);
  /** The installed version's notes, shown in the tab when no update is available. */
  readonly currentNotesHtml = computed(() => {
    const v = this.update.currentVersion();
    const notes = this.history().find(n => n.version === v)?.notes;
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
    const md = this.history().map(n => `### ${n.version}\n\n${n.notes}`).join('\n\n');
    this.historyHtml.set(this.markdown.render(md || 'Brak opisu zmian.'));
  }

  /** Tool list of a rule open: which rule and where (fixed position — the rules list scrolls). */
  readonly ruleMenu = signal<{ index: number; top: number; left: number; width: number } | null>(null);

  toggleRuleMenu(index: number, event: Event): void {
    if (this.ruleMenu()?.index === index) return this.ruleMenu.set(null);
    const box = ((event.currentTarget as HTMLElement).parentElement as HTMLElement).getBoundingClientRect();
    this.ruleMenu.set({ index, top: box.bottom + 4, left: box.left, width: Math.max(box.width, 180) });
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
    this.tab.set(id);
  }

  /** Arrow keys / Home / End move between tabs (WAI-ARIA tabs pattern). */
  onTabKey(event: KeyboardEvent): void {
    const ids = SETTINGS_TABS.map(t => t.id);
    const i = ids.indexOf(this.tab());
    const next =
      event.key === 'ArrowDown' || event.key === 'ArrowRight' ? (i + 1) % ids.length
      : event.key === 'ArrowUp' || event.key === 'ArrowLeft' ? (i - 1 + ids.length) % ids.length
      : event.key === 'Home' ? 0
      : event.key === 'End' ? ids.length - 1
      : -1;
    if (next < 0) return;
    event.preventDefault();
    this.tab.set(ids[next]);
    // focus follows the selection once the button state has rendered
    setTimeout(() => document.getElementById(`tab-${ids[next]}`)?.focus());
  }

  /** The saved profile the form matches (same URL, key and model), if any. */
  readonly activeProfile = computed(() => {
    const f = this.settings.form();
    if (!f) return null;
    return (
      (f.profiles ?? []).find(p => sameUrl(p.apiBase, f.apiBase) && p.apiKey === f.apiKey && p.model === f.model)
        ?.name ?? null
    );
  });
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