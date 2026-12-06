/** Tool calls some local models write as text (`<tool_call>…`, Qwen3-Coder `<function=…>`,
 *  Mistral `[TOOL_CALLS]`): the backend runs them, so the streamed answer hides them — also
 *  while a block is still arriving (no closing tag yet). */
export function hideToolCallText(text: string): string {
  return text
    .replace(/<tool_call>[\s\S]*?(<\/tool_call>|$)/g, '')
    .replace(/<function=[\s\S]*?(<\/function>|$)/g, '')
    .replace(/\[TOOL_CALLS\][\s\S]*$/, '')
    .trim();
}
