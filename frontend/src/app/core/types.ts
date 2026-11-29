/** Mirrors of the Rust backend payloads (serde `camelCase`). */

export interface AppSettings {
  apiBase: string;
  apiKey: string;
  models: string[];
  /** Last-selected model; empty until picked in settings. */
  model?: string;
  temperature: number;
  topP: number;
  stream: boolean;
  agentEnabled: boolean;
  theme: string;
  /** Registered MCP servers (persisted by the backend). */
  mcpServers?: McpServer[];
}

export interface Session {
  id: string;
  title: string;
  createdAt: number;
  updatedAt: number;
}

export interface Message {
  id: number;
  role: string;
  content: string;
  toolCalls: string | null;
  toolCallId: string | null;
  toolName: string | null;
  isError: number;
  timestamp: number;
}

export interface StreamChunkPayload {
  sessionId: string;
  delta: string;
}

export interface StreamDonePayload {
  sessionId: string;
  fullText: string;
}

export interface StreamErrorPayload {
  sessionId: string;
  message: string;
}

export interface SettingsPatch {
  apiBase?: string;
  apiKey?: string;
  model?: string;
  temperature?: number;
  topP?: number;
  stream?: boolean;
  agentEnabled?: boolean;
  theme?: string;
}

export interface ChatRequest {
  sessionId: string;
  message: string;
  model: string;
}

// ---------------------------------------------------------------------------
// Connection testing
// ---------------------------------------------------------------------------

export interface TestConnectionParams {
  apiBase: string;
  apiKey: string;
  model?: string;
}

/** Result of a connection probe (backend returns a friendly Polish message). */
export interface ConnectionStatus {
  ok: boolean;
  message: string;
  /** Model ids known to the endpoint (API test only). */
  models?: string[];
}

// ---------------------------------------------------------------------------
// MCP servers
// ---------------------------------------------------------------------------

export interface McpServer {
  id: string;
  name: string;
  /** "stdio" (local process) or "sse" (remote endpoint). */
  transport: string;
  /** stdio only. */
  command: string;
  /** stdio only. */
  args: string[];
  /** sse only. */
  url: string;
}

/** Payload for add/update (id-less); the backend assigns `id` on add. */
export interface McpServerInput {
  name: string;
  transport: string;
  command: string;
  args: string[];
  url: string;
}

/** Probe outcome for one server (row status / dialog status line). */
export interface McpTestResult {
  ok: boolean;
  message: string;
}
