import { Injectable } from '@angular/core';
import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import { listen, UnlistenFn } from '@tauri-apps/api/event';
import {
  AgentNoticePayload,
  Part,
  ProbeItem,
  AgentSteeredPayload,
  MemoryEntry,
  FileChange,
  RestoreReport,
  SessionSummary,
  ReleaseNotes,
  RequestEntry,
  GitBranches,
  KitItem,
  KnowledgeBase,
  ScheduledTask,
  KnowledgeProgress,
  ProjectCheck,
  ProcessInfo,
  MessageSearch,
  UpdateProgress,
  UpdateStatus,
  AgentToolPayload,
  AppSettings,
  AttachmentCheck,
  AttachmentInput,
  ChatRequest,
  ConnectionParams,
  ConnectionStatus,
  McpServer,
  McpServerInput,
  McpTestResult,
  Message,
  ServerModels,
  Session,
  UsageStats,
  BackupInfo,
  CopyInfo,
  LegacyData,
  ImportParts,
  ImportReport,
  SessionTitlePayload,
  QuickAskPayload,
  SettingsPatch,
  StreamChunkPayload,
  StreamDonePayload,
  StreamErrorPayload,
  StreamReasoningPayload,
  StreamUsagePayload,
  ToolDecision,
  VersionInfo,
  ReplyVersion,
  SubtaskPayload,
  ModelCapabilities,
  ModelEfforts,
} from './types';

/** Event names emitted by the backend (mirror of `ipc::events` in Rust). */
export const EVENTS = {
  chatDelta: 'chat/delta',
  chatDone: 'chat/done',
  chatError: 'chat/error',
  chatReasoning: 'chat/reasoning',
  chatUsage: 'chat/usage',
  agentTool: 'agent/tool',
  agentNotice: 'agent/notice',
  agentSteered: 'agent/steered',
  agentSubtask: 'agent/subtask',
  knowledgeProgress: 'knowledge/progress',
  tasksChanged: 'tasks/changed',
  updateProgress: 'update/progress',
  sessionTitle: 'session/title',
  quickAsk: 'quick/ask',
  newChat: 'app/new-chat',
} as const;

/** Thin, testable boundary over the Tauri bridge. */
@Injectable({ providedIn: 'root' })
export class TauriService {
  getSettings(): Promise<AppSettings> {
    return invoke<AppSettings>('get_config');
  }

  saveSettings(patch: SettingsPatch): Promise<AppSettings> {
    return invoke<AppSettings>('set_config', { patch });
  }

  refreshModels(): Promise<string[]> {
    return invoke<string[]>('refresh_models');
  }

  /** Probes `GET {apiBase}/models`; without params the saved settings are used. */
  testConnection(params?: ConnectionParams): Promise<ConnectionStatus> {
    return invoke<ConnectionStatus>('test_connection', { params: params ?? null });
  }

  /** A problem found while the backend started (e.g. recovered database), or null. */
  startupNotice(): Promise<string | null> {
    return invoke<string | null>('startup_notice');
  }

  /** The folders a session works in: the first is the project, the others were added to it. */
  setSessionFolders(sessionId: string, dirs: string[]): Promise<void> {
    return invoke<void>('set_session_folders', { sessionId, dirs });
  }

  /** Shows a folder in the file manager. */
  openFolder(dir: string): Promise<void> {
    return invoke<void>('open_folder', { dir });
  }

  /** Opens a terminal window in a folder. */
  openTerminal(dir: string): Promise<void> {
    return invoke<void>('open_terminal', { dir });
  }

  /** Git branches of a folder; `null` = not a repository. */
  gitBranches(dir: string): Promise<GitBranches | null> {
    return invoke<GitBranches | null>('git_branches', { dir });
  }

  /** Switches the folder to another branch; rejects with git's message when it refuses. */
  /** A separate copy of the project (git worktree) on a new branch; returns its folder. */
  createProjectCopy(dir: string, branch: string): Promise<string> {
    return invoke<string>('create_project_copy', { dir, branch });
  }

  /** Merges the copy into the main folder; returns the branch there. */
  mergeProjectCopy(dir: string): Promise<string> {
    return invoke<string>('merge_project_copy', { dir });
  }

  /** Removes the copy; returns the main folder. */
  removeProjectCopy(dir: string): Promise<string> {
    return invoke<string>('remove_project_copy', { dir });
  }

  switchGitBranch(dir: string, branch: string): Promise<GitBranches> {
    return invoke<GitBranches>('switch_git_branch', { dir, branch });
  }

  /** "Rozgałęź": a new session with the conversation up to `messageId` (that reply included). */
  forkSession(sessionId: string, messageId: number): Promise<Session> {
    return invoke<Session>('fork_session', { sessionId, messageId });
  }

  /** Agent mode of one session; `null` = the default from the settings. */
  setSessionAgent(sessionId: string, agent: boolean | null): Promise<void> {
    return invoke<void>('set_session_agent', { sessionId, agent });
  }

  /** Usage statistics of the last `days` days (`null` = everything). */
  usageStats(days: number | null): Promise<UsageStats> {
    return invoke<UsageStats>('usage_stats', { days });
  }

  /** Ustawienia → Dane: save dialog + JSON file; null = cancelled. */
  exportData(): Promise<string | null> {
    return invoke<string | null>('export_data');
  }

  /** Open dialog + import of the chosen parts; null = cancelled. */
  importData(parts: ImportParts): Promise<ImportReport | null> {
    return invoke<ImportReport | null>('import_data', { parts });
  }

  /** Ustawienia → MCP: save dialog + file with the given text; the path, null = cancelled. */
  exportMcpFile(text: string): Promise<string | null> {
    return invoke<string | null>('export_mcp_file', { text });
  }

  /** Open dialog + the file's text (nothing is saved); null = cancelled. */
  importMcpFile(): Promise<string | null> {
    return invoke<string | null>('import_mcp_file');
  }

  /** Data an older build left in the crate's `target` folder, to offer for import (`legacy.rs`). */
  legacyData(): Promise<LegacyData | null> {
    return invoke<LegacyData | null>('legacy_data');
  }

  /** Imports `path` on the next start; true = the app restarts now, false = start it again by hand. */
  importLegacyData(path: string): Promise<boolean> {
    return invoke<boolean>('import_legacy_data', { path });
  }

  /** What a ZIP copy holds; `null` path = the user picks the file; `null` = dialog cancelled. */
  inspectBackupCopy(path: string | null): Promise<CopyInfo | null> {
    return invoke<CopyInfo | null>('inspect_backup_copy', { path });
  }

  /** Restores the copy at the next start; true = the app restarts now, false = start it again. */
  restoreBackupCopy(path: string): Promise<boolean> {
    return invoke<boolean>('restore_backup_copy', { path });
  }

  backupInfo(): Promise<BackupInfo> {
    return invoke<BackupInfo>('backup_info');
  }

  backupNow(): Promise<BackupInfo> {
    return invoke<BackupInfo>('backup_now');
  }

  openBackupFolder(): Promise<void> {
    return invoke<void>('open_backup_folder');
  }

  /** Read-only mode of the session (chip "Tylko odczyt"). */
  /** "Mniej narzędzi": the chat's agent gets the core tools only. */
  setSessionLeanTools(sessionId: string, leanTools: boolean): Promise<void> {
    return invoke<void>('set_session_lean_tools', { sessionId, leanTools });
  }
  /** MCP servers (ids) switched off for the chat; empty = all on. */
  setSessionMcpOff(sessionId: string, off: string[]): Promise<void> {
    return invoke<void>('set_session_mcp_off', { sessionId, off });
  }
  /** Groups of built-in tools switched off for the chat; empty = all on. */
  setSessionToolsOff(sessionId: string, off: string[]): Promise<void> {
    return invoke<void>('set_session_tools_off', { sessionId, off });
  }
  /** "Autonomiczny w projekcie": what stays in the chat's folders runs without asking. */
  setSessionInProject(sessionId: string, inProject: boolean): Promise<void> {
    return invoke<void>('set_session_in_project', { sessionId, inProject });
  }
  /** Full access (risky): the agent's tool calls run without asking. */
  setSessionAutonomous(sessionId: string, autonomous: boolean): Promise<void> {
    return invoke<void>('set_session_autonomous', { sessionId, autonomous });
  }
  setSessionReadOnly(sessionId: string, readOnly: boolean): Promise<void> {
    return invoke<void>('set_session_read_only', { sessionId, readOnly });
  }

  /** The session's assistant (`null` = none); returns the session with the model and mode it switched to. */
  setSessionAssistant(sessionId: string, assistant: string | null): Promise<Session> {
    return invoke<Session>('set_session_assistant', { sessionId, assistant });
  }

  /** What `model` can do (`capability::describe`), on a chat's connection, with lists being edited. */
  modelCapabilities(
    model: string,
    sessionId?: string,
    modelEfforts?: ModelEfforts[],
  ): Promise<ModelCapabilities> {
    return invoke<ModelCapabilities>('model_capabilities', { model, sessionId, modelEfforts });
  }

  /** The voluntary check of `model` on the active connection (nothing is kept by it). */
  probeModel(model: string): Promise<ProbeItem[]> {
    return invoke<ProbeItem[]>('probe_model', { model });
  }

  /** Keeps (`true`/`false`) or forgets (`null`) the verdict about `part` of `model`. */
  setModelCheck(model: string, part: Part, works: boolean | null): Promise<AppSettings> {
    return invoke<AppSettings>('set_model_check', { model, part, works });
  }

  /** Forgets everything known about `model` on the active server. */
  forgetModelChecks(model: string): Promise<AppSettings> {
    return invoke<AppSettings>('forget_model_checks', { model });
  }

  /** The chat's connection profile (`null` = follow the active connection). */
  setSessionProfile(sessionId: string, profile: string | null): Promise<void> {
    return invoke<void>('set_session_profile', { sessionId, profile });
  }

  /** Files of the session's folders matching `query` (relative paths, for "@" in the composer). */
  projectFiles(dirs: string[], query: string): Promise<string[]> {
    return invoke<string[]>('project_files', { dirs, query });
  }

  /** Files of the project's `.agents` folder: rules, skills, commands, roles. */
  projectKit(dir: string): Promise<KitItem[]> {
    return invoke<KitItem[]>('project_kit', { dir });
  }

  /** Switches one of them on or off for this project; resolves to the new list. */
  setProjectKit(dir: string, path: string, enabled: boolean): Promise<KitItem[]> {
    return invoke<KitItem[]>('set_project_kit', { dir, path, enabled });
  }

  /** The command that checks the project after the agent's edits. */
  projectCheck(dir: string): Promise<ProjectCheck> {
    return invoke<ProjectCheck>('project_check', { dir });
  }

  setProjectCheck(dir: string, command: string, enabled: boolean): Promise<void> {
    return invoke('set_project_check', { dir, command, enabled });
  }

  /** Opens the `.agents` folder (created when there is none). */
  openProjectKit(dir: string): Promise<void> {
    return invoke<void>('open_project_kit', { dir });
  }

  /** Native folder picker; `null` when cancelled. */
  pickFolder(): Promise<string | null> {
    return invoke<string | null>('pick_folder');
  }

  /** Opens an http(s) link in the default browser (other schemes are refused). */
  openUrl(url: string): Promise<void> {
    return invoke<void>('open_url', { url });
  }

  /** Version of the running app (from tauri.conf.json). */
  appVersion(): Promise<string> {
    return getVersion();
  }

  /** Asks the update server (Ustawienia → Aktualizacje) for a newer version. */
  checkUpdate(): Promise<UpdateStatus> {
    return invoke<UpdateStatus>('check_update');
  }

  /** Downloads and installs the newer version, then restarts the app (resolves only on error). */
  installUpdate(): Promise<void> {
    return invoke<void>('install_update');
  }

  /** Downloads the newer version and checks its signature without installing; returns its version. */
  downloadUpdate(): Promise<string> {
    return invoke<string>('download_update');
  }

  /** Installs the version fetched by `downloadUpdate`, then restarts (resolves only on error). */
  installDownloadedUpdate(): Promise<void> {
    return invoke<void>('install_downloaded_update');
  }

  /** Memory between conversations ("Pamięć" view). */
  listMemories(): Promise<MemoryEntry[]> {
    return invoke<MemoryEntry[]>('list_memories');
  }

  /** Dictation: the text of a recording (WAV, base64) from the user's speech server. */
  transcribe(audio: string): Promise<string> {
    return invoke<string>('transcribe', { audio });
  }

  scheduledTasks(): Promise<ScheduledTask[]> {
    return invoke<ScheduledTask[]>('scheduled_tasks');
  }

  /** Creates (empty id) or changes a task; returns its id. */
  saveScheduledTask(task: ScheduledTask): Promise<string> {
    return invoke<string>('save_scheduled_task', { task });
  }

  deleteScheduledTask(id: string): Promise<void> {
    return invoke('delete_scheduled_task', { id });
  }

  /** Runs a task now; `false` = it is already running. */
  runScheduledTask(id: string): Promise<boolean> {
    return invoke<boolean>('run_scheduled_task', { id });
  }

  /** A scheduled task started or ended. */
  onTasksChanged(handler: () => void): Promise<UnlistenFn> {
    return listen(EVENTS.tasksChanged, () => handler());
  }

  knowledgeBases(): Promise<KnowledgeBase[]> {
    return invoke<KnowledgeBase[]>('knowledge_bases');
  }

  /** Creates a base (empty `id`) or renames it; returns its id. */
  saveKnowledgeBase(id: string, name: string): Promise<string> {
    return invoke<string>('save_knowledge_base', { id, name });
  }

  deleteKnowledgeBase(id: string): Promise<void> {
    return invoke('delete_knowledge_base', { id });
  }

  /** Native dialog, then the picked files are read; `false` = cancelled. */
  addKnowledgeFiles(id: string, folder: boolean): Promise<boolean> {
    return invoke<boolean>('add_knowledge_files', { id, folder });
  }

  removeKnowledgeSource(id: string, path: string): Promise<void> {
    return invoke('remove_knowledge_source', { id, path });
  }

  refreshKnowledge(id: string): Promise<void> {
    return invoke('refresh_knowledge', { id });
  }

  setSessionKnowledge(sessionId: string, bases: string[]): Promise<void> {
    return invoke('set_session_knowledge', { sessionId, bases });
  }

  onKnowledgeProgress(handler: (p: KnowledgeProgress) => void): Promise<UnlistenFn> {
    return listen<KnowledgeProgress>(EVENTS.knowledgeProgress, (e) => handler(e.payload));
  }

  createMemory(title: string, content: string): Promise<MemoryEntry> {
    return invoke<MemoryEntry>('create_memory', { title, content });
  }

  updateMemory(id: string, title: string, content: string): Promise<MemoryEntry> {
    return invoke<MemoryEntry>('update_memory', { id, title, content });
  }

  deleteMemory(id: string): Promise<void> {
    return invoke<void>('delete_memory', { id });
  }

  openMemoryFolder(): Promise<void> {
    return invoke<void>('open_memory_folder');
  }

  /** Notes of the version the updater just installed (once), else null. */
  /** Every version's notes from the built-in CHANGELOG.md, newest first ("Co nowego"). */
  releaseHistory(): Promise<ReleaseNotes[]> {
    return invoke<ReleaseNotes[]>('release_history');
  }

  /** Request inspector: the session's last requests to the model, newest first. */
  requestLog(sessionId: string): Promise<RequestEntry[]> {
    return invoke<RequestEntry[]>('request_log', { sessionId });
  }

  /** Tool cards of the agent reply running in this session (empty when none runs). */
  liveToolCalls(sessionId: string): Promise<AgentToolPayload[]> {
    return invoke<AgentToolPayload[]>('live_tool_calls', { sessionId });
  }

  /** Background processes the agent started in this session. */
  sessionProcesses(sessionId: string): Promise<ProcessInfo[]> {
    return invoke<ProcessInfo[]>('session_processes', { sessionId });
  }

  stopProcess(sessionId: string, id: string): Promise<void> {
    return invoke<void>('stop_process', { sessionId, id });
  }

  releaseNotes(): Promise<ReleaseNotes | null> {
    return invoke<ReleaseNotes | null>('release_notes');
  }

  onUpdateProgress(handler: (p: UpdateProgress) => void): Promise<UnlistenFn> {
    return listen<UpdateProgress>(EVENTS.updateProgress, (e) => handler(e.payload));
  }

  /** Saves the session as Markdown (Downloads), shows it in Explorer; returns the path. */
  exportSession(sessionId: string): Promise<string> {
    return invoke<string>('export_session', { sessionId });
  }

  /** Keeps a preview page; returns the address of its sandboxed frame. */
  putArtifact(html: string): Promise<string> {
    return invoke<string>('put_artifact', { html });
  }

  /** Saves an artifact's code in Downloads; returns the path. */
  saveArtifact(kind: string, code: string): Promise<string> {
    return invoke<string>('save_artifact', { kind, code });
  }

  /** Sessions whose messages contain `query` (case and Polish letters ignored), with an excerpt. */
  /** Pins the session to the top of the list (or unpins it); resolves to the pin time. */
  setSessionPinned(sessionId: string, pinned: boolean): Promise<number> {
    return invoke<number>('set_session_pinned', { sessionId, pinned });
  }

  searchMessages(query: string): Promise<MessageSearch> {
    return invoke<MessageSearch>('search_messages', { query });
  }

  listSessions(): Promise<Session[]> {
    return invoke<Session[]>('list_sessions');
  }

  createSession(title: string): Promise<Session> {
    return invoke<Session>('create_session', { title });
  }

  renameSession(id: string, title: string): Promise<void> {
    return invoke<void>('rename_session', { id, title });
  }

  /** Deletes the session with its subtasks; resolves to every id removed. */
  deleteSession(id: string): Promise<string[]> {
    return invoke<string[]>('delete_session', { id });
  }

  /** Whether a reply of the session still runs (a pane coming back to it takes it up). */
  replyRunning(sessionId: string): Promise<boolean> {
    return invoke<boolean>('reply_running', { sessionId });
  }

  getMessages(sessionId: string): Promise<Message[]> {
    return invoke<Message[]>('get_messages', { sessionId });
  }

  chatStream(req: ChatRequest): Promise<void> {
    return invoke<void>('chat_stream', { req });
  }

  chatAgent(req: ChatRequest): Promise<void> {
    return invoke<void>('chat_agent', { req });
  }

  /** TabbyAPI: the loaded model and the models on the server (rejects when unsupported). */
  serverModels(): Promise<ServerModels> {
    return invoke<ServerModels>('server_models');
  }

  /** TabbyAPI: loads a model (admin key). */
  loadModel(name: string): Promise<void> {
    return invoke<void>('load_model', { name });
  }

  /** TabbyAPI: frees the server's memory (admin key). */
  unloadModel(): Promise<void> {
    return invoke<void>('unload_model');
  }

  /** Exact token count of `text` (null when the server cannot count). */
  countTokens(text: string): Promise<number | null> {
    return invoke<number | null>('count_tokens', { text });
  }

  /** Versions of the reply to the last question (null when there is only one). */
  replyVersions(sessionId: string): Promise<VersionInfo | null> {
    return invoke<VersionInfo | null>('reply_versions', { sessionId });
  }

  /** Shows version `index` (1-based) of the last reply. */
  /** Shows that version of the last reply; returns its model (the conversation now uses it). */
  switchReplyVersion(sessionId: string, index: number): Promise<string | null> {
    return invoke<string | null>('switch_reply_version', { sessionId, index });
  }

  /** Every version of the last reply (empty when there is only one). */
  replyVersionList(sessionId: string): Promise<ReplyVersion[]> {
    return invoke<ReplyVersion[]>('reply_version_list', { sessionId });
  }

  /**
   * Puts back the files an agent reply changed. Files changed after it stay unless listed in
   * `force`; the report says what happened to each.
   */
  restoreCheckpoint(
    sessionId: string,
    checkpointId: string,
    force: string[],
  ): Promise<RestoreReport> {
    return invoke<RestoreReport>('restore_checkpoint', { sessionId, checkpointId, force });
  }

  /** What an agent reply changed in each file (backup against the disk now). */
  checkpointChanges(sessionId: string, checkpointId: string): Promise<FileChange[]> {
    return invoke<FileChange[]>('checkpoint_changes', { sessionId, checkpointId });
  }

  /** "Cofnij" on one hunk of "Pokaż zmiany"; resolves with the file's changes now. */
  revertHunk(
    sessionId: string,
    checkpointId: string,
    path: string,
    header: string,
    force: boolean,
  ): Promise<FileChange> {
    return invoke<FileChange>('revert_hunk', { sessionId, checkpointId, path, header, force });
  }

  /** "Cofnij plik": one file as it was before the reply (`force`: also when changed later). */
  revertFile(
    sessionId: string,
    checkpointId: string,
    path: string,
    force: boolean,
  ): Promise<FileChange> {
    return invoke<FileChange>('revert_file', { sessionId, checkpointId, path, force });
  }

  /** Summarizes the older part of the session now; null = too short to summarize. */
  compactSession(sessionId: string, model: string): Promise<SessionSummary | null> {
    return invoke<SessionSummary | null>('compact_session', { sessionId, model });
  }

  /** Summary of a compacted session (messages up to `upto` reach the model only through it). */
  /** The fragments of documents that went with a user message. */
  messageContext(messageId: number): Promise<string | null> {
    return invoke<string | null>('message_context', { messageId });
  }

  sessionSummary(sessionId: string): Promise<SessionSummary | null> {
    return invoke<SessionSummary | null>('session_summary', { sessionId });
  }

  /** Streams the rest of a reply cut off by max_tokens, appended to the same stored message. */
  continueReply(sessionId: string, messageId: number, model: string): Promise<void> {
    return invoke<void>('continue_reply', { sessionId, messageId, model });
  }

  /** Keeps `messageId` (optionally with new text) and removes what followed — "Ponów" / edit. */
  rewindSession(sessionId: string, messageId: number, content: string | null): Promise<void> {
    return invoke<void>('rewind_session', { sessionId, messageId, content });
  }

  /** What the model will get from a picked file; rejects with the reason it cannot be used. */
  /** `model` = the one that will read it: its context decides whether the file goes whole. */
  inspectAttachment(input: AttachmentInput, model: string): Promise<AttachmentCheck> {
    return invoke<AttachmentCheck>('inspect_attachment', { input, model });
  }

  /** Context window of `model` in tokens (setting or server-reported), null when unknown. */
  modelContext(model: string): Promise<number | null> {
    return invoke<number | null>('model_context', { model });
  }

  /** A stored image attachment as a `data:` URL (history thumbnails). */
  attachmentImage(id: number): Promise<string | null> {
    return invoke<string | null>('attachment_image', { id });
  }

  /** Answers a tool call waiting for approval; `false` if it is no longer waiting. */
  resolveToolCall(sessionId: string, callId: string, decision: ToolDecision): Promise<boolean> {
    return invoke<boolean>('resolve_tool_call', { sessionId, callId, decision });
  }

  /** Stops the reply running for the session; resolves `false` if none was running. */
  cancelChat(sessionId: string): Promise<boolean> {
    return invoke<boolean>('cancel_chat', { sessionId });
  }

  listMcpServers(): Promise<McpServer[]> {
    return invoke<McpServer[]>('list_mcp_servers');
  }

  addMcpServer(input: McpServerInput): Promise<McpServer> {
    return invoke<McpServer>('add_mcp_server', { input });
  }

  updateMcpServer(id: string, input: McpServerInput): Promise<McpServer> {
    return invoke<McpServer>('update_mcp_server', { id, input });
  }

  /** Signs in to a remote MCP server in the browser; ends when the user is done there. */
  loginMcpServer(url: string): Promise<void> {
    return invoke('login_mcp_server', { url });
  }

  cancelMcpLogin(): Promise<void> {
    return invoke('cancel_mcp_login');
  }

  logoutMcpServer(url: string): Promise<void> {
    return invoke('logout_mcp_server', { url });
  }

  deleteMcpServer(id: string): Promise<void> {
    return invoke<void>('delete_mcp_server', { id });
  }

  testMcpServer(input: McpServerInput): Promise<McpTestResult> {
    return invoke<McpTestResult>('test_mcp_server', { input });
  }

  onChunk(handler: (p: StreamChunkPayload) => void): Promise<UnlistenFn> {
    return listen<StreamChunkPayload>(EVENTS.chatDelta, (e) => handler(e.payload));
  }

  onReasoning(handler: (p: StreamReasoningPayload) => void): Promise<UnlistenFn> {
    return listen<StreamReasoningPayload>(EVENTS.chatReasoning, (e) => handler(e.payload));
  }

  /** Usage of each model call of a running reply (the context meter follows agent steps). */
  onUsage(handler: (p: StreamUsagePayload) => void): Promise<UnlistenFn> {
    return listen<StreamUsagePayload>(EVENTS.chatUsage, (e) => handler(e.payload));
  }

  onAgentTool(handler: (p: AgentToolPayload) => void): Promise<UnlistenFn> {
    return listen<AgentToolPayload>(EVENTS.agentTool, (e) => handler(e.payload));
  }

  /** The running agent took the oldest `count` messages sent with `steerChat`. */
  /** Progress of a subtask (`delegate_task`): its card in the parent chat, the sidebar, a pane showing it. */
  onSubtask(handler: (p: SubtaskPayload) => void): Promise<UnlistenFn> {
    return listen<SubtaskPayload>(EVENTS.agentSubtask, (e) => handler(e.payload));
  }

  onAgentSteered(handler: (p: AgentSteeredPayload) => void): Promise<UnlistenFn> {
    return listen<AgentSteeredPayload>(EVENTS.agentSteered, (e) => handler(e.payload));
  }

  /** A message for the agent working on `sessionId`; `false` = no run takes it (send it later). */
  steerChat(sessionId: string, message: string): Promise<boolean> {
    return invoke<boolean>('steer_chat', { sessionId, message });
  }

  onAgentNotice(handler: (p: AgentNoticePayload) => void): Promise<UnlistenFn> {
    return listen<AgentNoticePayload>(EVENTS.agentNotice, (e) => handler(e.payload));
  }

  /** The model named a session after its first exchange. */
  onSessionTitle(handler: (p: SessionTitlePayload) => void): Promise<UnlistenFn> {
    return listen<SessionTitlePayload>(EVENTS.sessionTitle, (e) => handler(e.payload));
  }

  /** A question typed in the quick-ask window (main window: send it as a new chat). */
  onQuickAsk(handler: (text: string) => void): Promise<UnlistenFn> {
    return listen<QuickAskPayload>(EVENTS.quickAsk, (e) => handler(e.payload.text));
  }

  /** "Nowa rozmowa" picked in the tray menu. */
  onNewChat(handler: () => void): Promise<UnlistenFn> {
    return listen(EVENTS.newChat, () => handler());
  }

  /** Quick-ask window: hands the question to the main window and hides itself. */
  quickAsk(text: string): Promise<void> {
    return invoke<void>('quick_ask', { text });
  }

  /** The main window starts hidden; this shows it once the app has drawn its first frame. */
  windowReady(): Promise<void> {
    return invoke<void>('window_ready');
  }

  /** Quick-ask window: hides it (Esc). */
  hideQuickAsk(): Promise<void> {
    return invoke<void>('hide_quick_ask');
  }

  onDone(handler: (p: StreamDonePayload) => void): Promise<UnlistenFn> {
    return listen<StreamDonePayload>(EVENTS.chatDone, (e) => handler(e.payload));
  }

  onError(handler: (p: StreamErrorPayload) => void): Promise<UnlistenFn> {
    return listen<StreamErrorPayload>(EVENTS.chatError, (e) => handler(e.payload));
  }
}
