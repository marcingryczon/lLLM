/**
 * Types shared with the Rust backend.
 *
 * Everything crossing the Tauri bridge is GENERATED from Rust by ts-rs into
 * `./generated/` (run `cargo test` in `src-tauri/` to regenerate, then commit).
 * Never hand-write a payload type here — derive `TS` on the Rust struct instead.
 */

export type { AgentNoticePayload } from './generated/AgentNoticePayload';
export type { AgentSteeredPayload } from './generated/AgentSteeredPayload';
export type { SubtaskPayload } from './generated/SubtaskPayload';
export type { AvailableUpdate } from './generated/AvailableUpdate';
export type { UpdateStatus } from './generated/UpdateStatus';
export type { UpdateProgress } from './generated/UpdateProgress';
export type { ReleaseNotes } from './generated/ReleaseNotes';
export type { RequestEntry } from './generated/RequestEntry';
export type { ProcessInfo } from './generated/ProcessInfo';
export type { ContextFile } from './generated/ContextFile';
export type { KitItem } from './generated/KitItem';
export type { ScheduledTask } from './generated/ScheduledTask';
export type { KnowledgeBase } from './generated/KnowledgeBase';
export type { KnowledgeProgress } from './generated/KnowledgeProgress';
export type { ProjectCheck } from './generated/ProjectCheck';
export type { GitBranches } from './generated/GitBranches';
export type { KitKind } from './generated/KitKind';
export type { MessageHit } from './generated/MessageHit';
export type { MessageSearch } from './generated/MessageSearch';
export type { Assistant } from './generated/Assistant';
export type { MemoryEntry } from './generated/MemoryEntry';
export type { UsageStats } from './generated/UsageStats';
export type { BackupInfo } from './generated/BackupInfo';
export type { LegacyData } from './generated/LegacyData';
export type { CopyInfo } from './generated/CopyInfo';
export type { ImportParts } from './generated/ImportParts';
export type { ImportReport } from './generated/ImportReport';
export type { ModelUsage } from './generated/ModelUsage';
export type { DayUsage } from './generated/DayUsage';
export type { FileChange } from './generated/FileChange';
export type { RestoreReport } from './generated/RestoreReport';
export type { FailedFile } from './generated/FailedFile';
export type { DiffHunk } from './generated/DiffHunk';
export type { SessionSummary } from './generated/SessionSummary';
export type { AgentToolPayload } from './generated/AgentToolPayload';
export type { AppSettings } from './generated/AppSettings';
export type { ConnectionProfile } from './generated/ConnectionProfile';
export type { AttachmentCheck } from './generated/AttachmentCheck';
export type { AttachmentInfo } from './generated/AttachmentInfo';
export type { AttachmentInput } from './generated/AttachmentInput';
export type { ChatRequest } from './generated/ChatRequest';
export type { ConnectionParams } from './generated/ConnectionParams';
export type { ConnectionStatus } from './generated/ConnectionStatus';
export type { McpServer } from './generated/McpServer';
export type { McpServerInput } from './generated/McpServerInput';
export type { Message } from './generated/Message';
export type { ReplyStats } from './generated/ReplyStats';
export type { Session } from './generated/Session';
export type { ServerModels } from './generated/ServerModels';
export type { SessionTitlePayload } from './generated/SessionTitlePayload';
export type { QuickAskPayload } from './generated/QuickAskPayload';
export type { SettingsPatch } from './generated/SettingsPatch';
export type { StreamChunkPayload } from './generated/StreamChunkPayload';
export type { StreamDonePayload } from './generated/StreamDonePayload';
export type { StreamErrorPayload } from './generated/StreamErrorPayload';
export type { StreamReasoningPayload } from './generated/StreamReasoningPayload';
export type { StreamUsagePayload } from './generated/StreamUsagePayload';
export type { ToolDecision } from './generated/ToolDecision';
export type { ToolRule } from './generated/ToolRule';
export type { PromptTemplate } from './generated/PromptTemplate';
export type { ModelEfforts } from './generated/ModelEfforts';
export type { ModelCapabilities } from './generated/ModelCapabilities';
export type { ModelCheck } from './generated/ModelCheck';
export type { Part } from './generated/Part';
export type { ProbeItem } from './generated/ProbeItem';
export type { Verdict } from './generated/Verdict';
export type { VersionInfo } from './generated/VersionInfo';
export type { ReplyVersion } from './generated/ReplyVersion';
export type { CheckpointInfo } from './generated/CheckpointInfo';

import type { ProbeStatus } from './generated/ProbeStatus';

/** Probe outcome for one MCP server (row status / dialog status line). */
export type McpTestResult = ProbeStatus;
