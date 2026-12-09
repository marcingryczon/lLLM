import { McpServer, McpServerInput } from '../../core/types';
import { t } from '../../core/i18n/i18n';

/** Shown instead of an environment value (usually a token); saving it back keeps the saved value. */
export const MASK = '•••';

/** What saving the JSON does: servers by name — new ones added, changed ones updated, missing ones removed. */
export interface McpPlan {
  add: McpServerInput[];
  update: { id: string; input: McpServerInput }[];
  remove: string[];
}

/** The servers in the common `mcpServers` format (as Claude Desktop and others write it). */
export function serversJson(servers: McpServer[]): string {
  const entries = servers.map((s) => [
    s.name,
    s.transport === 'http' || s.transport === 'sse'
      ? { type: s.transport, url: s.url, ...(s.trusted ? { trusted: true } : {}) }
      : {
          command: s.command,
          args: s.args,
          ...(Object.keys(s.env).length
            ? { env: Object.fromEntries(Object.keys(s.env).map((k) => [k, MASK])) }
            : {}),
          ...(s.cwd ? { cwd: s.cwd } : {}),
          ...(s.trusted ? { trusted: true } : {}),
        },
  ]);
  return JSON.stringify({ mcpServers: Object.fromEntries(entries) }, null, 2);
}

type Json = Record<string, unknown>;

function isObject(v: unknown): v is Json {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

/** `type`/`transport` names used by other apps → ours; without one a `…/sse` URL means legacy SSE. */
function transportOf(entry: Json, url: string): 'http' | 'sse' {
  const kind = String(entry['type'] ?? entry['transport'] ?? '')
    .toLowerCase()
    .replace(/[-_]/g, '');
  if (kind === 'sse') return 'sse';
  if (kind) return 'http';
  return /\/sse\/?$/i.test(url.split('?')[0]) ? 'sse' : 'http';
}

function server(name: string, entry: unknown): McpServerInput | string {
  const bad = (field: string) => t('mcp.json-bad-field', { name, field });
  if (!isObject(entry)) return t('mcp.json-bad-server', { name });
  // Ours ("Zaufany" in the form): other apps' files do not have it.
  const trusted = entry['trusted'] ?? false;
  if (typeof trusted !== 'boolean') return bad('trusted');
  const url = entry['url'] ?? entry['serverUrl'];
  if (typeof url === 'string' && url.trim()) {
    const u = url.trim();
    return {
      name,
      transport: transportOf(entry, u),
      command: '',
      args: [],
      url: u,
      env: {},
      cwd: '',
      trusted,
    };
  }
  const command = entry['command'];
  if (typeof command !== 'string' || !command.trim()) return t('mcp.json-bad-server', { name });
  const args = entry['args'] ?? [];
  if (!Array.isArray(args) || args.some((a) => typeof a !== 'string')) return bad('args');
  const env = entry['env'] ?? {};
  if (!isObject(env) || Object.values(env).some((v) => typeof v !== 'string')) return bad('env');
  const cwd = entry['cwd'] ?? '';
  if (typeof cwd !== 'string') return bad('cwd');
  return {
    name,
    transport: 'stdio',
    command: command.trim(),
    args: (args as string[]).map((a) => a.trim()).filter(Boolean),
    url: '',
    env: env as Record<string, string>,
    cwd: cwd.trim(),
    trusted,
  };
}

/** Servers from the edited JSON: `{ "mcpServers": { name: {...} } }` or the bare name map. */
export function parseServersJson(text: string): { servers: McpServerInput[] } | { error: string } {
  let root: unknown;
  try {
    root = JSON.parse(text);
  } catch (e) {
    return { error: t('mcp.json-invalid', { error: e instanceof Error ? e.message : String(e) }) };
  }
  const map = isObject(root) && 'mcpServers' in root ? root['mcpServers'] : root;
  if (!isObject(map)) return { error: t('mcp.json-not-object') };
  const servers: McpServerInput[] = [];
  for (const [rawName, entry] of Object.entries(map)) {
    const name = rawName.trim();
    if (!name) return { error: t('mcp.json-no-name') };
    const parsed = server(name, entry);
    if (typeof parsed === 'string') return { error: parsed };
    servers.push(parsed);
  }
  return { servers };
}

function sameEnv(a: Partial<Record<string, string>>, b: Partial<Record<string, string>>): boolean {
  const ka = Object.keys(a).sort();
  const kb = Object.keys(b).sort();
  return ka.length === kb.length && ka.every((k, i) => k === kb[i] && a[k] === b[k]);
}

function same(a: McpServerInput, b: McpServerInput): boolean {
  return (
    a.trusted === b.trusted &&
    a.transport === b.transport &&
    a.command === b.command &&
    a.url === b.url &&
    a.cwd === b.cwd &&
    a.args.length === b.args.length &&
    a.args.every((x, i) => x === b.args[i]) &&
    sameEnv(a.env, b.env)
  );
}

/** What to add, update and remove so the saved servers match the JSON (matched by name). */
export function planChanges(
  current: McpServer[],
  wanted: McpServerInput[],
): McpPlan | { error: string } {
  const plan: McpPlan = { add: [], update: [], remove: [] };
  const seen = new Set<string>();
  for (const w of wanted) {
    if (seen.has(w.name)) return { error: t('mcp.json-duplicate', { name: w.name }) };
    seen.add(w.name);
    const old = current.find((s) => s.name === w.name);
    const env: Record<string, string> = {};
    for (const [key, value] of Object.entries(w.env)) {
      if (value !== MASK) env[key] = value ?? '';
      else if (old?.env[key] !== undefined) env[key] = old.env[key]!;
      else return { error: t('mcp.json-masked', { name: w.name, key }) };
    }
    const input = { ...w, env };
    if (!old) plan.add.push(input);
    else if (!same(old, input)) plan.update.push({ id: old.id, input });
  }
  plan.remove = current.filter((s) => !seen.has(s.name)).map((s) => s.id);
  return plan;
}
