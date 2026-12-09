import { describe, expect, it } from 'vitest';
import { McpServer } from '../../core/types';
import { MASK, parseServersJson, planChanges, serversJson } from './mcp-json';

const fs: McpServer = {
  id: 'id-fs',
  name: 'fs',
  transport: 'stdio',
  command: 'npx',
  args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\\Dane'],
  url: '',
  env: { TOKEN: 'sekret' },
  cwd: '',
  trusted: false,
};
const blender: McpServer = {
  id: 'id-bl',
  name: 'blender',
  transport: 'sse',
  command: '',
  args: [],
  url: 'http://127.0.0.1:8888/sse',
  env: {},
  cwd: '',
  trusted: false,
};

describe('serversJson', () => {
  it('writes the common mcpServers format with secrets hidden', () => {
    const parsed = JSON.parse(serversJson([fs, blender]));
    expect(parsed.mcpServers.fs).toEqual({
      command: 'npx',
      args: ['-y', '@modelcontextprotocol/server-filesystem', 'D:\\Dane'],
      env: { TOKEN: MASK },
    });
    expect(parsed.mcpServers.blender).toEqual({ type: 'sse', url: 'http://127.0.0.1:8888/sse' });
  });
});

describe('parseServersJson', () => {
  it('reads what serversJson writes, and a bare name → server map', () => {
    const back = parseServersJson(serversJson([fs, blender]));
    expect('servers' in back && back.servers.map((s) => [s.name, s.transport])).toEqual([
      ['fs', 'stdio'],
      ['blender', 'sse'],
    ]);
    const bare = parseServersJson('{"git": {"command": "uvx", "args": ["mcp-server-git"]}}');
    expect('servers' in bare && bare.servers[0]).toEqual({
      name: 'git',
      transport: 'stdio',
      command: 'uvx',
      args: ['mcp-server-git'],
      url: '',
      env: {},
      cwd: '',
      trusted: false,
    });
  });

  it('understands the transport names other apps write', () => {
    const json = JSON.stringify({
      mcpServers: {
        a: { url: 'http://h/mcp', type: 'streamable-http' },
        b: { url: 'http://h/mcp', transport: 'streamableHttp' },
        c: { url: 'http://h:8888/sse' },
        d: { url: 'http://h/mcp' },
        e: { serverUrl: 'http://h/x', type: 'http' },
      },
    });
    const r = parseServersJson(json);
    expect('servers' in r && r.servers.map((s) => s.transport)).toEqual([
      'http',
      'http',
      'sse',
      'http',
      'http',
    ]);
  });

  it('says what is wrong instead of saving half of it', () => {
    const err = (text: string) => {
      const r = parseServersJson(text);
      return 'error' in r ? r.error : null;
    };
    expect(err('{"mcpServers": {')).toMatch(/JSON/);
    expect(err('[1, 2]')).toBeTruthy();
    expect(err('{"mcpServers": {"x": {"args": []}}}')).toMatch(/„x”/);
    expect(err('{"mcpServers": {"x": {"command": "a", "args": "b"}}}')).toMatch(/„x”/);
    expect(err('{"mcpServers": {"x": {"command": "a", "env": {"K": 1}}}}')).toMatch(/„x”/);
    expect(err('{"mcpServers": {" ": {"command": "a"}}}')).toBeTruthy();
  });

  it('an empty object means no servers', () => {
    expect(parseServersJson('{"mcpServers": {}}')).toEqual({ servers: [] });
  });
});

describe('planChanges', () => {
  it('adds new names, updates changed ones, removes missing ones, leaves the rest', () => {
    const parsed = parseServersJson(
      JSON.stringify({
        mcpServers: {
          fs: { command: 'npx', args: ['-y', 'inny'], env: { TOKEN: MASK } },
          git: { command: 'uvx', args: ['mcp-server-git'] },
        },
      }),
    );
    if (!('servers' in parsed)) throw new Error(parsed.error);
    const plan = planChanges([fs, blender], parsed.servers);
    if ('error' in plan) throw new Error(plan.error);
    expect(plan.add.map((s) => s.name)).toEqual(['git']);
    expect(plan.update).toHaveLength(1);
    expect(plan.update[0].id).toBe('id-fs');
    expect(plan.update[0].input.env).toEqual({ TOKEN: 'sekret' });
    expect(plan.update[0].input.args).toEqual(['-y', 'inny']);
    expect(plan.remove).toEqual(['id-bl']);
  });

  it('the unchanged JSON changes nothing', () => {
    const parsed = parseServersJson(serversJson([fs, blender]));
    if (!('servers' in parsed)) throw new Error(parsed.error);
    expect(planChanges([fs, blender], parsed.servers)).toEqual({ add: [], update: [], remove: [] });
  });

  it('a hidden value needs a saved one, and names must be unique', () => {
    const masked = parseServersJson(
      `{"mcpServers": {"nowy": {"command": "a", "env": {"K": "${MASK}"}}}}`,
    );
    if (!('servers' in masked)) throw new Error(masked.error);
    const plan = planChanges([], masked.servers);
    expect('error' in plan && plan.error).toMatch(/K/);

    const twice = [
      { ...blender, id: undefined },
      { ...blender, id: undefined },
    ].map(({ id: _id, ...s }) => s);
    const dup = planChanges([], twice);
    expect('error' in dup && dup.error).toMatch(/blender/);
  });
});

describe('trusted servers', () => {
  it('"trusted": true is written, read back and saved as a change', () => {
    const json = serversJson([{ ...blender, trusted: true }, fs]);
    expect(JSON.parse(json).mcpServers.blender.trusted).toBe(true);
    expect(JSON.parse(json).mcpServers.fs.trusted).toBeUndefined();
    const parsed = parseServersJson(json);
    if (!('servers' in parsed)) throw new Error(parsed.error);
    expect(parsed.servers.map((s) => s.trusted)).toEqual([true, false]);
    const plan = planChanges([blender, fs], parsed.servers);
    if ('error' in plan) throw new Error(plan.error);
    expect(plan.update.map((u) => [u.id, u.input.trusted])).toEqual([['id-bl', true]]);
    expect(parseServersJson('{"x": {"command": "a", "trusted": "tak"}}')).toHaveProperty('error');
  });
});
