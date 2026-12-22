import { render, screen, fireEvent } from '@testing-library/angular';
import { ToolsMenuComponent } from './tools-menu.component';

const MCP = [
  { id: 'a', name: 'lmock', on: true },
  { id: 'b', name: 'blender', on: false },
];
const TOOLS = [
  { id: 'git', name: 'Git', on: true },
  { id: 'memory', name: 'Pamięć', on: false },
];

test('przycisk obok pola pisania mówi, ile serwerów MCP jest włączonych, i przełącza jeden', async () => {
  const mcpToggled = vi.fn();
  await render(ToolsMenuComponent, { inputs: { mcp: MCP, tools: TOOLS }, on: { mcpToggled } });
  const button = screen.getByRole('button', { name: /narzędzia tej rozmowy/i });
  expect(button).toHaveTextContent('MCP 1/2');
  expect(button.getAttribute('aria-label')).toContain('MCP: 1 z 2');
  expect(button.getAttribute('aria-label')).toContain('Pamięć');
  fireEvent.click(button);
  const group = await screen.findByRole('group', { name: 'Serwery MCP' });
  expect(group).toBeInTheDocument();
  fireEvent.click(screen.getByRole('switch', { name: 'blender' }));
  expect(mcpToggled).toHaveBeenCalledExactlyOnceWith('b');
});

test('wbudowane narzędzia mają własne przełączniki; Esc zamyka tylko panel', async () => {
  const toolToggled = vi.fn();
  await render(ToolsMenuComponent, { inputs: { mcp: [], tools: TOOLS }, on: { toolToggled } });
  const button = screen.getByRole('button', { name: /narzędzia tej rozmowy/i });
  expect(button).toHaveTextContent('Narzędzia');
  fireEvent.click(button);
  const git = await screen.findByRole('switch', { name: 'Git' });
  expect(git).toHaveAttribute('aria-checked', 'true');
  expect(screen.getByRole('switch', { name: 'Pamięć' })).toHaveAttribute('aria-checked', 'false');
  expect(screen.queryByRole('group', { name: 'Serwery MCP' })).toBeNull();
  fireEvent.click(git);
  expect(toolToggled).toHaveBeenCalledExactlyOnceWith('git');
  fireEvent.keyDown(git, { key: 'Escape' });
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(button).toHaveFocus();
});

test('bez niczego do przełączenia przycisku nie ma', async () => {
  await render(ToolsMenuComponent, { inputs: { mcp: [], tools: [] } });
  expect(screen.queryByRole('button')).toBeNull();
});
