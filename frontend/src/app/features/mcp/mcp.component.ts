import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { envToText, isRemote, McpModel, McpTransport } from './mcp.model';
import { exportJson, type McpImport, mergeImport, serversJson } from './mcp-json';
import type { McpServer } from '../../core/types';
import { TauriService } from '../../core/tauri.service';
import { AppState } from '../../core/app-state';
import { TranslatePipe } from '../../core/i18n/translate.pipe';
import { t } from '../../core/i18n/i18n';

/**
 * MCP servers view (`MCP v3 · serwery` mockup): one card like the settings — the server list
 * on the left (status dot, transport), the selected server edited in place on the right,
 * Usuń / Testuj / Zapisz in a fixed footer. No dialog, no page scroll.
 */
@Component({
  selector: 'app-mcp',
  imports: [TranslatePipe],
  templateUrl: './mcp.component.html',
  styleUrl: './mcp.component.scss',
  providers: [McpModel],
})
export class McpComponent implements OnInit {
  readonly mcp = inject(McpModel);
  private readonly tauri = inject(TauriService);
  private readonly state = inject(AppState);
  /** MCP tools described only once a local model asks for them. */
  readonly onDemand = computed(() => this.state.settings()?.mcpOnDemand !== false);
  /** Right side: the selected server's form or the JSON preview. */
  readonly view = signal<'server' | 'json'>('server');
  /** Raw "one argument per line" text, kept as typed (blank lines while editing). */
  readonly argsText = signal('');
  /** Raw "KEY=value per line" text of the environment variables. */
  readonly envText = signal('');
  get transports(): { value: McpTransport; label: string }[] {
    return [
      { value: 'stdio', label: 'stdio' },
      { value: 'http', label: 'HTTP' },
      { value: 'sse', label: t('mcp.sse-legacy') },
    ];
  }
  readonly isRemote = isRemote;

  /** The JSON editor's text (`mcpServers` format), filled from the saved servers when opened. */
  readonly jsonText = signal('');
  /** After "Zapisz" in the JSON editor: what changed. */
  readonly jsonNote = signal<string | null>(null);
  /** What an imported file brought into the editor (not saved yet). */
  readonly imported = signal<McpImport | null>(null);
  /** Result of "Eksportuj…", or why a file could not be read or written. */
  readonly fileNote = signal<{ ok: boolean; text: string } | null>(null);
  /** The editor differs from the saved servers ("Przywróć" is offered). */
  readonly jsonDirty = computed(() => this.jsonText() !== serversJson(this.mcp.servers()));

  /** Saved name of the selected server (`null` for a new one). */
  readonly selectedName = computed(() => {
    const id = this.mcp.editingId();
    return id ? (this.mcp.servers().find((s) => s.id === id)?.name ?? null) : null;
  });

  /** Result of "Testuj połączenie" for the form, else the server's last probe. */
  readonly probe = computed(() => {
    const id = this.mcp.editingId();
    return this.mcp.draftStatus() ?? (id ? this.mcp.status(id) : undefined) ?? null;
  });

  async ngOnInit(): Promise<void> {
    await this.mcp.load();
    this.syncTexts();
    void this.mcp.testAll();
  }

  async toggleOnDemand(): Promise<void> {
    const before = this.state.settings();
    const on = !this.onDemand();
    if (before) this.state.setSettings({ ...before, mcpOnDemand: on });
    try {
      this.state.setSettings(await this.tauri.saveSettings({ mcpOnDemand: on }));
    } catch (error) {
      if (before) this.state.setSettings(before);
      this.fileNote.set({ ok: false, text: String(error) });
    }
  }

  transportLabel(t: string): string {
    return t === 'http' ? 'HTTP' : t === 'sse' ? 'SSE' : 'stdio';
  }

  isSelected(s: McpServer): boolean {
    return this.view() === 'server' && this.mcp.editingId() === s.id;
  }

  select(s: McpServer): void {
    this.view.set('server');
    this.mcp.draftStatus.set(null);
    this.mcp.startEdit(s.id);
    this.syncTexts();
  }

  /** "JSON" toggles the editor; leaving it goes back to the server being edited (or a new one). */
  toggleJson(): void {
    if (this.view() === 'json') this.closeJson();
    else {
      this.resetJson();
      this.view.set('json');
    }
  }

  onJson(text: string): void {
    this.jsonText.set(text);
    this.jsonNote.set(null);
  }

  /** Back to the saved servers ("Przywróć"). */
  resetJson(): void {
    this.jsonText.set(serversJson(this.mcp.servers()));
    this.mcp.jsonError.set(null);
    this.jsonNote.set(null);
    this.imported.set(null);
  }

  /** "Eksportuj…": the saved servers as a file in the `mcpServers` format. */
  async exportFile(): Promise<void> {
    this.fileNote.set(null);
    try {
      const path = await this.tauri.exportMcpFile(exportJson(this.mcp.servers()));
      if (path) this.fileNote.set({ ok: true, text: t('mcp.exported', { path }) });
    } catch (e) {
      this.fileError(e instanceof Error ? e.message : String(e));
    }
  }

  /**
   * "Importuj…": the file only fills the JSON editor. Its servers are commands to run, so
   * nothing is saved, started or connected before the user has seen them and saves.
   */
  async importFile(): Promise<void> {
    this.fileNote.set(null);
    try {
      const file = await this.tauri.importMcpFile();
      if (file === null) return;
      const editing = this.view() === 'json';
      const merged = mergeImport(editing ? this.jsonText() : serversJson(this.mcp.servers()), file);
      if ('error' in merged) return this.fileError(merged.error);
      this.resetJson();
      this.jsonText.set(merged.text);
      this.imported.set(merged);
      this.view.set('json');
    } catch (e) {
      this.fileError(e instanceof Error ? e.message : String(e));
    }
  }

  private fileError(text: string): void {
    this.fileNote.set({ ok: false, text });
  }

  /** Saves the edited JSON: servers added, changed and removed by name. */
  async saveJson(): Promise<void> {
    const done = await this.mcp.applyJson(this.jsonText());
    if (!done) return;
    this.jsonText.set(serversJson(this.mcp.servers()));
    this.imported.set(null);
    this.jsonNote.set(t('mcp.json-saved', done));
    void this.mcp.testAll();
  }

  closeJson(): void {
    const id = this.mcp.editingId();
    const server = id ? this.mcp.servers().find((s) => s.id === id) : undefined;
    if (server) this.select(server);
    else this.openAdd();
  }

  openAdd(): void {
    this.view.set('server');
    this.mcp.draftStatus.set(null);
    this.mcp.startAdd();
    this.syncTexts();
  }

  onEnv(text: string): void {
    this.envText.set(text);
    this.mcp.setEnvText(text);
  }

  onArgs(text: string): void {
    this.argsText.set(text);
    this.mcp.setArgsText(text);
  }

  async save(): Promise<void> {
    if (!(await this.mcp.submit())) return;
    this.syncTexts();
    const id = this.mcp.editingId();
    if (id) void this.mcp.testServer(id);
  }

  async removeSelected(): Promise<void> {
    const id = this.mcp.editingId();
    if (!id) return;
    await this.mcp.remove(id);
    this.syncTexts();
  }

  /** The textareas keep raw text; refill them when another server is opened. */
  private syncTexts(): void {
    const d = this.mcp.draft();
    this.argsText.set(d ? d.args.join('\n') : '');
    this.envText.set(d ? envToText(d.env) : '');
  }
}
