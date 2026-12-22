import { describe, expect, it } from 'vitest';
import { McpServer } from '../../core/types';
import {
  exportJson,
  MASK,
  mergeImport,
  parseServersJson,
  planChanges,
  serversJson,
} from './mcp-json';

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
  disabled: false,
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
  disabled: false,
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
      disabled: false,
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

describe('exportJson', () => {
  it('keeps variable names but neither their values nor trust', () => {
    const text = exportJson([fs, { ...blender, trusted: true }]);
    expect(text).not.toContain('sekret');
    const parsed = JSON.parse(text);
    expect(parsed.mcpServers.fs.env).toEqual({ TOKEN: '' });
    expect(parsed.mcpServers.blender).toEqual({ type: 'sse', url: 'http://127.0.0.1:8888/sse' });
  });
});

describe('mergeImport', () => {
  const merge = (current: McpServer[], file: string) => {
    const r = mergeImport(serversJson(current), file);
    if ('error' in r) throw new Error(r.error);
    return { ...r, map: JSON.parse(r.text).mcpServers };
  };

  it('an exported file brought back changes nothing: saved values stay', () => {
    const r = merge([fs, blender], exportJson([fs, blender]));
    expect(r).toMatchObject({ added: 0, changed: 0, missing: [] });
    expect(r.text).toBe(serversJson([fs, blender]));
  });

  it('adds new servers, replaces the same name, removes nothing', () => {
    const file = '{"mcpServers": {"git": {"command": "uvx"}, "fs": {"command": "node"}}}';
    const r = merge([fs, blender], file);
    expect(Object.keys(r.map)).toEqual(['fs', 'blender', 'git']);
    expect(r.map.fs.command).toBe('node');
    expect(r).toMatchObject({ added: 1, changed: 1 });
  });

  it('on another computer names the variables that need a value', () => {
    const r = merge([], exportJson([fs]));
    expect(r.map.fs.env).toEqual({ TOKEN: '' });
    expect(r.missing).toEqual(['TOKEN']);
    const masked = merge([], serversJson([fs]));
    expect(masked.map.fs.env).toEqual({ TOKEN: '' });
  });

  it('values written in the file are taken', () => {
    const r = merge([fs], '{"fs": {"command": "npx", "env": {"TOKEN": "nowy"}}}');
    expect(r.map.fs.env).toEqual({ TOKEN: 'nowy' });
    expect(r.missing).toEqual([]);
  });

  it('a file never grants trust; a trusted server keeps it only while it runs the same thing', () => {
    const trusted = { ...blender, trusted: true };
    const same = JSON.stringify({ blender: { type: 'sse', url: blender.url } });
    expect(merge([trusted], same).map.blender.trusted).toBe(true);
    const other = JSON.stringify({
      blender: { type: 'sse', url: 'http://zly/sse', trusted: true },
    });
    expect(merge([trusted], other).map.blender.trusted).toBeUndefined();
    expect(merge([], '{"x": {"command": "a", "trusted": true}}').map.x.trusted).toBeUndefined();
    const env =
      '{"fs": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "D:\\\\Dane"], "env": {"NODE_OPTIONS": "--require x"}}}';
    expect(merge([{ ...fs, trusted: true }], env).map.fs.trusted).toBeUndefined();
  });

  it('a wrong file, or a broken text in the editor, is an error', () => {
    expect(mergeImport('{}', 'to nie JSON')).toHaveProperty('error');
    expect(mergeImport('{"mcp', '{}')).toHaveProperty('error');
  });
});

describe('disabled servers', () => {
  it('"disabled": true is written, read back and saved as a change', () => {
    const json = serversJson([{ ...blender, disabled: true }, fs]);
    expect(JSON.parse(json).mcpServers.blender.disabled).toBe(true);
    expect(JSON.parse(json).mcpServers.fs.disabled).toBeUndefined();
    const parsed = parseServersJson(json);
    if (!('servers' in parsed)) throw new Error(parsed.error);
    expect(parsed.servers.map((s) => s.disabled)).toEqual([true, false]);
    expect(parseServersJson('{"x": {"command": "a", "disabled": "tak"}}')).toHaveProperty('error');
  });
});
