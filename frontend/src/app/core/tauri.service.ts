import { Injectable } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { listen, UnlistenFn } from '@tauri-apps/api/event';
import {
  AgentNoticePayload,
  AgentToolPayload,
  AppSettings,
  ChatRequest,
  ConnectionParams,
  ConnectionStatus,
  McpServer,
  McpServerInput,
  McpTestResult,
  Message,
  Session,
  SettingsPatch,
  StreamChunkPayload,
  StreamDonePayload,
  StreamErrorPayload,
  StreamReasoningPayload,
  ToolDecision,
} from './types';

/** Event names emitted by the backend (mirror of `ipc::events` in Rust). */
export const EVENTS = {
  chatDelta: 'chat/delta',
  chatDone: 'chat/done',
  chatError: 'chat/error',
  chatReasoning: 'chat/reasoning',
  agentTool: 'agent/tool',
  agentNotice: 'agent/notice',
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

  listSessions(): Promise<Session[]> {
    return invoke<Session[]>('list_sessions');
  }

  createSession(title: string): Promise<Session> {
    return invoke<Session>('create_session', { title });
  }

  renameSession(id: string, title: string): Promise<void> {
    return invoke<void>('rename_session', { id, title });
  }

  deleteSession(id: string): Promise<void> {
    return invoke<void>('delete_session', { id });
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

  onAgentTool(handler: (p: AgentToolPayload) => void): Promise<UnlistenFn> {
    return listen<AgentToolPayload>(EVENTS.agentTool, (e) => handler(e.payload));
  }

  onAgentNotice(handler: (p: AgentNoticePayload) => void): Promise<UnlistenFn> {
    return listen<AgentNoticePayload>(EVENTS.agentNotice, (e) => handler(e.payload));
  }

  onDone(handler: (p: StreamDonePayload) => void): Promise<UnlistenFn> {
    return listen<StreamDonePayload>(EVENTS.chatDone, (e) => handler(e.payload));
  }

  onError(handler: (p: StreamErrorPayload) => void): Promise<UnlistenFn> {
    return listen<StreamErrorPayload>(EVENTS.chatError, (e) => handler(e.payload));
  }
}
