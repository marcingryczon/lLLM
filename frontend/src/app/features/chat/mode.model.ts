import { computed, signal } from '@angular/core';
import type { AppState } from '../../core/app-state';
import type { TauriService } from '../../core/tauri.service';
import type { AppSettings, SettingsPatch } from '../../core/types';
import type { ChatMode } from '../../shared/ui/mode-menu/mode-menu.component';
import { t } from '../../core/i18n/i18n';
import { assistantLine } from './assistant';
import { Capabilities } from '../../core/capabilities';
import { effortLabel } from './effort';

/** How the chat on screen works: mode, internet, computer control, thinking level, assistant. */
export class ModeModel {
  constructor(
    private readonly state: AppState,
    private readonly tauri: TauriService,
    private readonly fail: (message: string) => void,
  ) {
    this.capabilities = new Capabilities(tauri);
    void this.loadKnowledge();
  }

  private readonly capabilities: Capabilities;

  /** Knowledge bases for the mode menu, with a line about their size. */
  readonly knowledgeItems = computed(() =>
    this.state.knowledgeBases().map((b) => ({
      id: b.id,
      name: b.name,
      line: t('knowledge.files', { count: b.docs }),
    })),
  );
  /** The chat's bases (ids of deleted ones left out). */
  readonly knowledgeOn = computed(() => {
    const on = this.state.sessionKnowledge();
    return this.state
      .knowledgeBases()
      .map((b) => b.id)
      .filter((id) => on.includes(id));
  });

  private async loadKnowledge(): Promise<void> {
    if (this.state.knowledgeBases().length) return;
    const bases = await this.tauri.knowledgeBases().catch(() => []);
    this.state.knowledgeBases.set(bases);
  }

  /** Turns a knowledge base of this chat on or off. */
  async toggleKnowledge(id: string): Promise<void> {
    const before = this.knowledgeOn();
    const bases = before.includes(id) ? before.filter((x) => x !== id) : [...before, id];
    this.state.sessionKnowledge.set(bases);
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionKnowledge(sessionId, bases);
      this.state.patchSession(sessionId, { knowledge: bases });
    } catch (e) {
      this.state.sessionKnowledge.set(before);
      this.fail(String(e));
    }
  }

  /** The MCP servers of the settings with their state in this chat. */
  readonly mcpItems = computed(() => {
    const off = this.state.sessionMcpOff();
    // A server switched off in Ustawienia → MCP is in no chat, so the menu does not list it.
    return (this.state.settings()?.mcpServers ?? [])
      .filter((s) => !s.disabled)
      .map((s) => ({
        id: s.id,
        name: s.name,
        on: !off.includes(s.id),
      }));
  });
  /** How many saved servers this chat has switched off (ids of removed servers do not count). */
  readonly mcpOffCount = computed(() => this.mcpItems().filter((s) => !s.on).length);

  /** The servers for the tools button: only the agent has them, and not with "Mniej narzędzi". */
  readonly mcpShown = computed(() => (this.agentOn() && !this.lean() ? this.mcpItems() : []));

  /** The groups of built-in tools this chat could get now, with their state (`tools::group_of`). */
  readonly toolItems = computed(() => {
    const agent = this.agentOn();
    const full = agent && !this.lean(); // "Mniej narzędzi" already leaves these four out
    const groups: [string, string, boolean][] = [
      ['git', t('tools.git'), full],
      ['processes', t('tools.processes'), full],
      ['mcp-admin', t('tools.mcp-admin'), full],
      ['delegate', t('tools.delegate'), full],
      ['computer', t('mode.computer'), agent && this.computerUse()],
      ['memory', t('tools.memory'), this.state.settings()?.memoryEnabled === true],
    ];
    const off = this.state.sessionToolsOff();
    return groups
      .filter(([, , shown]) => shown)
      .map(([id, name]) => ({ id, name, on: !off.includes(id) }));
  });

  /** Turns a group of built-in tools on or off for this chat (see `toggleMcp` on the cost). */
  async toggleTool(id: string): Promise<void> {
    const before = this.state.sessionToolsOff();
    const off = before.includes(id) ? before.filter((x) => x !== id) : [...before, id];
    this.state.setToolsOff(off);
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionToolsOff(sessionId, off);
      this.state.patchSession(sessionId, { toolsOff: off });
    } catch (e) {
      this.state.setToolsOff(before);
      this.fail(String(e));
    }
  }

  /**
   * Turns an MCP server on or off for this chat. The tool list is part of the start of the
   * prompt, so the model server reads the whole prompt again once after a change; that is why
   * the chat keeps its choice until it is changed here.
   */
  async toggleMcp(id: string): Promise<void> {
    const before = this.state.sessionMcpOff();
    const off = before.includes(id) ? before.filter((x) => x !== id) : [...before, id];
    this.state.setMcpOff(off);
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionMcpOff(sessionId, off);
      this.state.patchSession(sessionId, { mcpOff: off });
    } catch (e) {
      this.state.setMcpOff(before);
      this.fail(String(e));
    }
  }

  /** The "Internet" switch: the model may search the web; saved right away. */
  readonly webSearch = computed(() => this.state.settings()?.webSearch === true);
  /** Agent mode of this chat: its own choice (the mode menu), else the default from the settings. */
  readonly agentOn = computed(
    () => this.state.sessionAgent() ?? this.state.settings()?.agentEnabled === true,
  );

  /** Agent, read-only and the two autonomous modes as one choice (they exclude each other). */
  readonly mode = computed((): ChatMode => {
    if (!this.agentOn()) return 'chat';
    if (this.autonomous()) return 'autonomous';
    if (this.inProject()) return 'project';
    return this.readOnly() ? 'read-only' : 'agent';
  });

  async setMode(mode: ChatMode): Promise<void> {
    if (mode === 'autonomous') {
      this.confirmAutonomous.set(true);
      return;
    }
    // Restrictions go first: nothing runs in a looser mode than the one before in between, and
    // turning the agent on again never brings the autonomous mode back unasked.
    if (this.autonomous()) await this.setAutonomous(false);
    if (this.inProject() !== (mode === 'project')) await this.setInProject(mode === 'project');
    if (this.readOnly() !== (mode === 'read-only')) await this.setReadOnly(mode === 'read-only');
    if (this.agentOn() !== (mode !== 'chat')) await this.setAgent(mode !== 'chat');
  }

  private async setAgent(on: boolean): Promise<void> {
    this.state.sessionAgent.set(on);
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionAgent(sessionId, on);
      this.state.patchSession(sessionId, { agent: on });
    } catch (e) {
      this.fail(String(e));
    }
  }

  /** Saved assistants (Ustawienia → Asystenci); the chip shows only when there is one. */
  readonly assistants = computed(() => this.state.settings()?.assistants ?? []);
  /** Id of the chat's assistant (null = none). */
  readonly assistantId = computed(() => this.state.sessionAssistant());
  readonly assistantItems = computed(() =>
    this.assistants().map((a) => ({ id: a.id, name: a.name, line: assistantLine(a) })),
  );

  /** Picks the chat's assistant: its model and agent mode apply at once (a new chat stores it later). */
  async pickAssistant(id: string | null): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId) {
      this.state.sessionAssistant.set(id);
      const a = this.assistants().find((x) => x.id === id);
      if (a?.model) this.state.setModel(a.model);
      if (a?.agent !== undefined && a.agent !== null) this.state.sessionAgent.set(a.agent);
      if (a?.leanTools !== undefined && a.leanTools !== null) {
        this.state.sessionLeanTools.set(a.leanTools);
      }
      return;
    }
    try {
      const s = await this.tauri.setSessionAssistant(sessionId, id);
      this.state.sessionAssistant.set(s.assistant ?? null);
      if (s.model) this.state.setModel(s.model);
      this.state.sessionAgent.set(s.agent ?? null);
      this.state.sessionLeanTools.set(s.leanTools ?? false);
      this.state.patchSession(sessionId, {
        assistant: s.assistant,
        model: s.model,
        agent: s.agent,
        leanTools: s.leanTools,
      });
    } catch (e) {
      this.fail(String(e));
    }
  }

  /** A profile picked here, shown before the sidebar's list catches up. */
  private readonly pickedProfile = signal<{ sessionId: string; id: string | null } | null>(null);

  /** The chat's connection profile (`null` = it follows the active connection). */
  readonly profileId = computed((): string | null => {
    const sessionId = this.state.sessionId();
    const picked = this.pickedProfile();
    if (picked && picked.sessionId === sessionId) return picked.id;
    return this.state.sessionList().find((s) => s.id === sessionId)?.profile ?? null;
  });

  /** Saved profiles for the mode menu; none for a new chat (it takes the active one at its first question). */
  readonly profileItems = computed(() => {
    if (!this.state.sessionId()) return [];
    return (this.state.settings()?.profiles ?? [])
      .flatMap((p) => (p.id ? [{ ...p, id: p.id }] : []))
      .map((p) => ({
        id: p.id,
        name: p.name,
        line: [p.model.trim(), hostOf(p.apiBase)].filter(Boolean).join(' · '),
      }));
  });

  /** Runs this chat on another saved connection (`null` = the active one); saved at once. */
  async pickProfile(id: string | null): Promise<void> {
    const sessionId = this.state.sessionId();
    if (!sessionId) return;
    try {
      await this.tauri.setSessionProfile(sessionId, id);
      this.pickedProfile.set({ sessionId, id });
      this.state.patchSession(sessionId, { profile: id ?? undefined });
    } catch (e) {
      this.fail(String(e));
    }
  }

  /** Read-only mode of this chat: the agent only looks. */
  readonly readOnly = computed(() => this.state.sessionReadOnly());

  /** "Mniej narzędzi": the agent of this chat gets the core tools only. */
  readonly lean = computed(() => this.state.sessionLeanTools());

  async toggleLean(): Promise<void> {
    const on = !this.lean();
    this.state.sessionLeanTools.set(on);
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionLeanTools(sessionId, on);
      this.state.patchSession(sessionId, { leanTools: on });
    } catch (e) {
      this.state.sessionLeanTools.set(!on);
      this.fail(String(e));
    }
  }

  /** "Autonomiczny w projekcie": what stays in the chat's folders runs without asking. */
  readonly inProject = computed(() => this.state.sessionInProject());

  /**
   * A chat without messages, in a folder where another chat works in the project mode: a button
   * offers the mode. Nothing is turned on by itself; full access is never offered.
   */
  readonly projectOffer = computed(() => {
    const dir = this.state.project();
    if (!dir || this.state.messages().length) return false;
    if (this.inProject() || this.autonomous() || this.readOnly()) return false;
    const here = folderKey(dir);
    const id = this.state.sessionId();
    return this.state
      .sessionList()
      .some(
        (s) => s.id !== id && s.inProject && !!s.projectDir && folderKey(s.projectDir) === here,
      );
  });

  private async setInProject(on: boolean): Promise<void> {
    this.state.sessionInProject.set(on);
    if (on) {
      // The backend does the same.
      this.state.sessionReadOnly.set(false);
      this.state.sessionAutonomous.set(false);
      if (!this.agentOn()) await this.setAgent(true);
    }
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionInProject(sessionId, on);
      this.state.patchSession(
        sessionId,
        on ? { inProject: true, readOnly: false, autonomous: false } : { inProject: false },
      );
    } catch (e) {
      this.state.sessionInProject.set(!on);
      this.fail(String(e));
    }
  }

  /** Full access of this chat (risky): every tool call runs without asking. */
  readonly autonomous = computed(() => this.state.sessionAutonomous());
  /** The confirmation shown before autonomous mode is turned on. */
  readonly confirmAutonomous = signal(false);

  async setAutonomous(on: boolean): Promise<void> {
    this.confirmAutonomous.set(false);
    this.state.sessionAutonomous.set(on);
    if (on) {
      this.state.sessionReadOnly.set(false); // the backend does the same
      this.state.sessionInProject.set(false);
      if (!this.agentOn()) await this.setAgent(true);
    }
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionAutonomous(sessionId, on);
      this.state.patchSession(
        sessionId,
        on ? { autonomous: true, readOnly: false, inProject: false } : { autonomous: false },
      );
    } catch (e) {
      this.fail(String(e));
    }
  }

  private async setReadOnly(on: boolean): Promise<void> {
    this.state.sessionReadOnly.set(on);
    if (on) {
      // The backend does the same.
      this.state.sessionAutonomous.set(false);
      this.state.sessionInProject.set(false);
    }
    const sessionId = this.state.sessionId();
    if (!sessionId) return; // a new chat: stored with the session on the first message
    try {
      await this.tauri.setSessionReadOnly(sessionId, on);
      this.state.patchSession(sessionId, { readOnly: on });
    } catch (e) {
      this.fail(String(e));
    }
  }

  /** The chat's assistant with a level of its own: it wins over the one picked in the menu. */
  private readonly effortAssistant = computed(() =>
    this.assistants().find((a) => a.id === this.assistantId() && a.effort),
  );
  readonly effortLockedBy = computed(() => this.effortAssistant()?.name ?? null);
  readonly effort = computed(
    () => this.effortAssistant()?.effort ?? this.state.settings()?.reasoningEffort ?? '',
  );
  /** Levels of the current model as the backend describes it on this chat's connection. */
  readonly efforts = computed(() => {
    const described = this.capabilities.of(this.state.model(), {
      sessionId: this.state.sessionId() ?? undefined,
      lists: this.state.settings()?.modelEfforts ?? [],
      checks: this.state.settings()?.modelChecks ?? [],
    });
    return (described?.thinking.levels ?? []).map((value) => ({
      value,
      label: effortLabel(value),
    }));
  });
  /** The stored level, or auto when the current model does not offer it (then nothing is sent). */
  readonly effortShown = computed(() =>
    this.efforts().some((e) => e.value === this.effort()) ? this.effort() : '',
  );

  /** auto + the model's levels. */
  readonly effortOptions = computed(() => [{ value: '', label: 'auto' }, ...this.efforts()]);
  async pickEffort(value: string): Promise<void> {
    await this.patchSettings({ reasoningEffort: value });
  }

  async toggleWeb(): Promise<void> {
    await this.patchSettings({ webSearch: !this.webSearch() });
  }

  /** The computer switch: computer control (agent mode only; every action still asks). */
  readonly computerUse = computed(() => this.state.settings()?.computerUse === true);

  async toggleComputer(): Promise<void> {
    if (!this.agentOn()) return; // greyed out: the desktop tools come with the agent
    await this.patchSettings({ computerUse: !this.computerUse() });
  }

  /** Applies a settings change at once (optimistic), saves it, rolls back on failure. */
  private async patchSettings(patch: SettingsPatch): Promise<void> {
    const before = this.state.settings();
    if (before) this.state.setSettings({ ...before, ...patch } as AppSettings);
    try {
      this.state.setSettings(await this.tauri.saveSettings(patch));
    } catch (e) {
      if (before) this.state.setSettings(before);
      this.state.setError(String(e));
    }
  }
}

/** One folder written two ways; Windows paths (with a drive letter) ignore case. */
function folderKey(dir: string): string {
  const path = dir.replace(/\\/g, '/').replace(/\/+$/, '');
  return /^[a-z]:/i.test(path) ? path.toLowerCase() : path;
}

/** `host:port` of an API address, for a short line under a profile's name. */
function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}
