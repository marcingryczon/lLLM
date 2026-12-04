import { Component, computed, inject, OnInit, signal } from '@angular/core';
import { envToText, isRemote, McpModel, McpTransport } from './mcp.model';
import type { McpServer } from '../../core/types';

/** MCP servers view (`MCP v2` mockup): list with probe status, JSON preview, add/edit dialog. */
@Component({
  selector: 'app-mcp',
  templateUrl: './mcp.component.html',
  styleUrl: './mcp.component.scss',
  providers: [McpModel],
  host: { '(document:keydown.escape)': 'closeDialog()' },
})
export class McpComponent implements OnInit {
  readonly mcp = inject(McpModel);
  readonly showJson = signal(false);
  /** Raw "one argument per line" text, kept as typed (blank lines while editing). */
  readonly argsText = signal('');
  /** Raw "KEY=value per line" text of the environment variables. */
  readonly envText = signal('');
  readonly transports: { value: McpTransport; label: string }[] = [
    { value: 'stdio', label: 'stdio' },
    { value: 'http', label: 'HTTP' },
    { value: 'sse', label: 'SSE (starszy)' },
  ];

  /** Read-only preview in the common `mcpServers` format. */
  readonly configJson = computed(() => {
    const entries = this.mcp
      .servers()
      .map(s => [
        s.name,
        isRemote(s.transport)
          ? { type: s.transport, url: s.url }
          : {
              command: s.command,
              args: s.args,
              // values are usually tokens: never shown in the preview
              ...(Object.keys(s.env).length
                ? { env: Object.fromEntries(Object.keys(s.env).map(k => [k, '•••'])) }
                : {}),
              ...(s.cwd ? { cwd: s.cwd } : {}),
            },
      ]);
    return JSON.stringify({ mcpServers: Object.fromEntries(entries) }, null, 2);
  });

  readonly isRemote = isRemote;
  readonly dialogTitle = computed(() => (this.mcp.editingId() ? 'Edytuj serwer' : 'Dodaj serwer'));

  async ngOnInit(): Promise<void> {
    await this.mcp.load();
    void this.mcp.testAll();
  }

  commandLine(s: McpServer): string {
    return isRemote(s.transport) ? s.url : [s.command, ...s.args].join(' ');
  }

  statusLabel(s: McpServer): string {
    const st = this.mcp.status(s.id);
    if (!st) return 'Nie sprawdzono';
    return st.ok ? 'Połączono' : 'Błąd połączenia';
  }

  openAdd(): void {
    this.mcp.startAdd();
    this.argsText.set('');
    this.envText.set('');
  }

  openEdit(s: McpServer): void {
    this.mcp.startEdit(s.id);
    this.argsText.set(s.args.join('\n'));
    this.envText.set(envToText(s.env));
  }

  onEnv(text: string): void {
    this.envText.set(text);
    this.mcp.setEnvText(text);
  }

  closeDialog(): void {
    if (this.mcp.draft()) this.mcp.cancel();
  }

  onArgs(text: string): void {
    this.argsText.set(text);
    this.mcp.setArgsText(text);
  }

  async save(): Promise<void> {
    const before = new Set(this.mcp.servers().map(s => s.id));
    const editing = this.mcp.editingId();
    if (!(await this.mcp.submit())) return;
    const id = editing ?? this.mcp.servers().find(s => !before.has(s.id))?.id;
    if (id) void this.mcp.testServer(id);
  }

  async remove(s: McpServer): Promise<void> {
    await this.mcp.remove(s.id);
  }
}
