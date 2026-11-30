export function agentPromptUsesFile(text: string): boolean {
  // Keep in sync with the backend's inline argument budget.
  return text.length > 4_000 || new TextEncoder().encode(text).length > 4_000;
}

export function splitAgentPrompt(text: string): string[] {
  const pageSize = 12_000;
  const pages: string[] = [];
  let start = 0;
  while (text.length - start > pageSize) {
    let end = start + pageSize;
    const newline = text.lastIndexOf("\n", end - 1);
    if (newline >= start + pageSize / 2) end = newline + 1;
    const next = text.charCodeAt(end);
    if (next >= 0xdc00 && next <= 0xdfff) end--;
    pages.push(text.slice(start, end));
    start = end;
  }
  pages.push(text.slice(start));
  return pages;
}
