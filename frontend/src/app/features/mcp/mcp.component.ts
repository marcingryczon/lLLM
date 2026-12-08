import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { envToText, isRemote, McpModel, McpTransport } from './mcp.model';
import type { McpServer } from '../../core/types';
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

  /** Read-only preview in the common `mcpServers` format. */
  readonly configJson = computed(() => {
    const entries = this.mcp.servers().map((s) => [
      s.name,
      isRemote(s.transport)
        ? { type: s.transport, url: s.url }
        : {
            command: s.command,
            args: s.args,
            // values are usually tokens: never shown in the preview
            ...(Object.keys(s.env).length
              ? { env: Object.fromEntries(Object.keys(s.env).map((k) => [k, '•••'])) }
              : {}),
            ...(s.cwd ? { cwd: s.cwd } : {}),
          },
    ]);
    return JSON.stringify({ mcpServers: Object.fromEntries(entries) }, null, 2);
  });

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

  /** "JSON" toggles the preview; leaving it goes back to the server being edited (or a new one). */
  toggleJson(): void {
    if (this.view() === 'json') this.closeJson();
    else this.view.set('json');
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
