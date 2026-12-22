// A stand-in MCP server over stdio for the window tests: `node fake-mcp.mjs <tool name>` offers one tool.
import { createInterface } from 'node:readline';

const tool = process.argv[2] ?? 'ping';
const send = (id, result) =>
  process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', id, result })}\n`);
createInterface({ input: process.stdin }).on('line', (line) => {
  const msg = JSON.parse(line);
  if (msg.id === undefined) return;
  if (msg.method === 'initialize') {
    send(msg.id, {
      protocolVersion: '2024-11-05',
      capabilities: { tools: {} },
      serverInfo: { name: 'fake', version: '1' },
    });
  } else if (msg.method === 'tools/list') {
    send(msg.id, {
      tools: [
        {
          name: tool,
          description: 'A stand-in tool.',
          inputSchema: { type: 'object', properties: {} },
        },
      ],
    });
  } else {
    send(msg.id, { content: [{ type: 'text', text: 'ok' }] });
  }
});
