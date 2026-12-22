import { computed, Injectable, signal } from '@angular/core';
import { TauriService } from '../../core/tauri.service';
import { McpServer, McpServerInput, McpTestResult } from '../../core/types';
import { t } from '../../core/i18n/i18n';
import { parseServersJson, planChanges } from './mcp-json';

export type McpTransport = 'stdio' | 'http' | 'sse';

/** Remote transports: configured by URL only. */
export function isRemote(transport: string): boolean {
  return transport === 'http' || transport === 'sse';
}

function emptyDraft(): McpServerInput {
  return {
    name: '',
    transport: 'stdio',
    command: '',
    args: [],
    url: '',
    env: {},
    cwd: '',
    trusted: false,
    disabled: false,
  };
}

/** `KEY=value` lines (blank lines and lines without `=` are skipped; values may contain `=`). */
export function parseEnv(text: string): Record<string, string> {
  const env: Record<string, string> = {};
  for (const line of text.split('\n')) {
    const i = line.indexOf('=');
    const key = i > 0 ? line.slice(0, i).trim() : '';
    if (key) env[key] = line.slice(i + 1).trim();
  }
  return env;
}

export function envToText(env: Partial<Record<string, string>>): string {
  return Object.entries(env)
    .map(([k, v]) => `${k}=${v ?? ''}`)
    .join('\n');
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * MCP servers view state: list, add/edit draft (dialog), per-server probe status.
 * Signal-based (zoneless CD).
 */
@Injectable()
export class McpModel {
  readonly servers = signal<McpServer[]>([]);
  readonly ready = signal(false);
  readonly error = signal<string | null>(null);
  /** Form on the right side of the view (the selected server or a new one); `null` = none. */
  readonly draft = signal<McpServerInput | null>(null);
  /** Id of the server being edited; `null` when adding a new one. */
  readonly editingId = signal<string | null>(null);
  private readonly statuses = signal<Record<string, McpTestResult>>({});
  /** Result of "Testuj połączenie" in the dialog (draft, not saved yet). */
  readonly draftStatus = signal<McpTestResult | null>(null);
  readonly draftTesting = signal(false);
  /** Why the edited JSON was not saved (`null` = no problem). */
  readonly jsonError = signal<string | null>(null);
  /** Servers that are switched on ("x z y serwerów połączone" counts only these). */
  readonly enabledCount = computed(() => this.servers().filter((s) => !s.disabled).length);
  readonly disabledCount = computed(() => this.servers().length - this.enabledCount());
  /** Switched-on servers whose last probe succeeded. */
  readonly connectedCount = computed(
    () => this.servers().filter((s) => !s.disabled && this.statuses()[s.id]?.ok).length,
  );

  constructor(private readonly tauri: TauriService) {}

  async load(): Promise<void> {
    try {
      this.servers.set(await this.tauri.listMcpServers());
      this.error.set(null);
      this.selectFirst();
    } catch (e) {
      this.servers.set([]);
      this.error.set(message(e));
    } finally {
      this.ready.set(true);
    }
  }

  startAdd(): void {
    this.editingId.set(null);
    this.draft.set(emptyDraft());
    this.error.set(null);
  }

  startEdit(id: string): void {
    const s = this.servers().find((x) => x.id === id);
    if (!s) return;
    const { id: _id, ...input } = s;
    this.editingId.set(id);
    this.draft.set({ ...input, args: [...input.args], env: { ...input.env } });
    this.error.set(null);
  }

  /** Opens the first server, or a new-server form when there is none. */
  selectFirst(): void {
    const first = this.servers()[0];
    if (first) this.startEdit(first.id);
    else this.startAdd();
  }

  cancel(): void {
    this.draft.set(null);
    this.editingId.set(null);
    this.draftStatus.set(null);
  }

  setName(v: string): void {
    this.patch({ name: v });
  }
  setTransport(v: McpTransport): void {
    this.patch({ transport: v });
  }
  setCommand(v: string): void {
    this.patch({ command: v });
  }
  setArgs(v: string[]): void {
    this.patch({ args: [...v] });
  }
  /** Arguments typed one per line; blank lines are dropped. */
  setArgsText(text: string): void {
    this.setArgs(
      text
        .split('\n')
        .map((a) => a.trim())
        .filter(Boolean),
    );
  }
  setUrl(v: string): void {
    this.patch({ url: v });
  }
  setEnvText(text: string): void {
    this.patch({ env: parseEnv(text) });
  }
  setCwd(v: string): void {
    this.patch({ cwd: v });
  }
  /** "Zaufany": the server's tools run without asking (only the user sets it). */
  setTrusted(v: boolean): void {
    this.patch({ trusted: v });
  }

  /**
   * Switches a saved server on or off at once (no "Zapisz" needed): a switched-off server keeps
   * its configuration but is not started in any chat and offers no tools. Other edits in the
   * form stay as they are.
   */
  async setEnabled(id: string, enabled: boolean): Promise<void> {
    const s = this.servers().find((x) => x.id === id);
    if (!s || !!s.disabled === !enabled) return;
    const { id: _id, ...input } = s;
    try {
      const updated = await this.tauri.updateMcpServer(id, { ...input, disabled: !enabled });
      this.servers.update((list) => list.map((x) => (x.id === id ? updated : x)));
      if (!enabled) this.statuses.update(({ [id]: _gone, ...rest }) => rest);
      if (this.editingId() === id) this.patch({ disabled: !enabled });
      this.error.set(null);
    } catch (e) {
      this.error.set(message(e));
    }
  }

  /** Validates and persists the draft. Returns `true` on success (the saved server stays selected). */
  async submit(): Promise<boolean> {
    const d = this.draft();
    if (!d) return false;
    const invalid = this.validate(d);
    if (invalid) {
      this.error.set(invalid);
      return false;
    }
    const input = this.normalize(d);
    try {
      const id = this.editingId();
      let savedId: string;
      if (id) {
        const updated = await this.tauri.updateMcpServer(id, input);
        this.servers.update((list) => list.map((s) => (s.id === id ? updated : s)));
        savedId = updated.id;
      } else {
        const added = await this.tauri.addMcpServer(input);
        this.servers.update((list) => [...list, added]);
        savedId = added.id;
      }
      this.draftStatus.set(null);
      this.startEdit(savedId);
      return true;
    } catch (e) {
      this.error.set(message(e));
      return false;
    }
  }

  async remove(id: string): Promise<void> {
    try {
      await this.tauri.deleteMcpServer(id);
      this.servers.update((list) => list.filter((s) => s.id !== id));
      this.statuses.update(({ [id]: _gone, ...rest }) => rest);
      if (this.editingId() === id) this.selectFirst();
    } catch (e) {
      this.error.set(message(e));
    }
  }

  /**
   * Saves servers edited as JSON (`mcpServers` format): matched by name, new ones are added,
   * changed ones updated, missing ones removed. Nothing is saved when the JSON is wrong.
   * Returns how many changed, or `null` with `jsonError` set.
   */
  async applyJson(
    text: string,
  ): Promise<{ added: number; changed: number; removed: number } | null> {
    const parsed = parseServersJson(text);
    const plan = 'servers' in parsed ? planChanges(this.servers(), parsed.servers) : parsed;
    if ('error' in plan) {
      this.jsonError.set(plan.error);
      return null;
    }
    try {
      for (const id of plan.remove) await this.tauri.deleteMcpServer(id);
      for (const { id, input } of plan.update) await this.tauri.updateMcpServer(id, input);
      for (const input of plan.add) await this.tauri.addMcpServer(input);
      this.jsonError.set(null);
      return { added: plan.add.length, changed: plan.update.length, removed: plan.remove.length };
    } catch (e) {
      this.jsonError.set(message(e));
      return null;
    } finally {
      // Also after a failure part-way: show what is saved now.
      const servers = await this.tauri.listMcpServers().catch(() => this.servers());
      this.servers.set(servers);
      this.statuses.update((m) =>
        Object.fromEntries(Object.entries(m).filter(([id]) => servers.some((s) => s.id === id))),
      );
      const id = this.editingId();
      if (id && !servers.some((s) => s.id === id)) this.selectFirst();
      else if (id) this.startEdit(id);
    }
  }

  async testServer(id: string): Promise<void> {
    const s = this.servers().find((x) => x.id === id);
    if (!s || s.disabled) return;
    const { id: _id, ...input } = s;
    let result: McpTestResult;
    try {
      result = await this.tauri.testMcpServer(input);
    } catch (e) {
      result = { ok: false, message: message(e) };
    }
    this.statuses.update((m) => ({ ...m, [id]: result }));
  }

  /** Probes the dialog's values without saving them. */
  async testDraft(): Promise<void> {
    const d = this.draft();
    if (!d) return;
    this.draftTesting.set(true);
    try {
      this.draftStatus.set(await this.tauri.testMcpServer(this.normalize(d)));
    } catch (e) {
      this.draftStatus.set({ ok: false, message: message(e) });
    } finally {
      this.draftTesting.set(false);
    }
  }

  /** The browser is open on the server's sign-in page. */
  readonly signingIn = signal(false);

  /** "Zaloguj się": waits for the user to finish in the browser, then probes the server again. */
  async signIn(): Promise<void> {
    const url = this.draft()?.url.trim();
    if (!url || this.signingIn()) return;
    this.signingIn.set(true);
    try {
      await this.tauri.loginMcpServer(url);
      await this.probeDraft();
    } catch (e) {
      this.draftStatus.set({ ok: false, message: message(e), needsLogin: true });
    } finally {
      this.signingIn.set(false);
    }
  }

  async cancelSignIn(): Promise<void> {
    await this.tauri.cancelMcpLogin();
  }

  async signOut(): Promise<void> {
    const url = this.draft()?.url.trim();
    if (!url) return;
    await this.tauri.logoutMcpServer(url);
    await this.probeDraft();
  }

  /** The draft's probe is also the saved server's when the form shows one. */
  private async probeDraft(): Promise<void> {
    await this.testDraft();
    const id = this.editingId();
    const result = this.draftStatus();
    if (id && result) this.statuses.update((m) => ({ ...m, [id]: result }));
  }

  async testAll(): Promise<void> {
    await Promise.all(this.servers().map((s) => this.testServer(s.id)));
  }

  status(id: string): McpTestResult | undefined {
    return this.statuses()[id];
  }

  private validate(d: McpServerInput): string | null {
    if (!d.name.trim()) return t('mcp.name-required');
    if (isRemote(d.transport) && !d.url.trim()) return t('mcp.url-required');
    if (d.transport === 'stdio' && !d.command.trim()) return t('mcp.command-required');
    return null;
  }

  /** Drops fields that do not apply to the chosen transport. */
  private normalize(d: McpServerInput): McpServerInput {
    const name = d.name.trim();
    const trusted = d.trusted;
    const disabled = d.disabled;
    return isRemote(d.transport)
      ? {
          name,
          transport: d.transport,
          command: '',
          args: [],
          url: d.url.trim(),
          env: {},
          cwd: '',
          trusted,
          disabled,
        }
      : {
          name,
          transport: 'stdio',
          command: d.command.trim(),
          args: d.args.map((a) => a.trim()).filter(Boolean),
          url: '',
          env: { ...d.env },
          cwd: d.cwd.trim(),
          trusted,
          disabled,
        };
  }

  private patch(p: Partial<McpServerInput>): void {
    this.draft.update((d) => (d ? { ...d, ...p } : d));
  }
}
