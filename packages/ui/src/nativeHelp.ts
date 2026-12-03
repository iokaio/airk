// SPDX-License-Identifier: Apache-2.0
// Display accessors for the native Help result. The original envelope is kept.
export const HELP_TOOL = 'airk_help';

export const helpObject = (value: unknown): Record<string, unknown> | undefined =>
  value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : undefined;

export function nativeHelpContent(envelope: unknown): Record<string, unknown> | undefined {
  const result = helpObject(envelope);
  const structured = helpObject(result?.structuredContent);
  if (structured) return structured;
  const block = Array.isArray(result?.content)
    ? result.content.map(helpObject).find(part => part?.type === 'text')
    : undefined;
  if (typeof block?.text !== 'string') return undefined;
  try { return helpObject(JSON.parse(block.text)); } catch { return undefined; }
}

export function helpHits(body: Record<string, unknown> | undefined, list: 'documents' | 'more' | 'topics') {
  const rows = body?.[list];
  return Array.isArray(rows) ? rows.flatMap(value => {
    const row = helpObject(value);
    return typeof row?.id === 'string' && typeof row.title === 'string' ? [{ id: row.id, title: row.title, text: typeof row.text === 'string' ? row.text : undefined }] : [];
  }) : [];
}
