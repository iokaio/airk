// SPDX-License-Identifier: Apache-2.0
// Full inert native evidence export shared by guided and general reads.
export function completeEvidenceMarkdown(original: unknown, request: unknown, heading = 'AIRK indexed evidence'): string {
  const raw = JSON.stringify(original, null, 2), input = JSON.stringify(request, null, 2);
  let fenceLength = 3;
  for (const [run] of ((raw ?? '') + (input ?? '')).matchAll(/`+/g)) fenceLength = Math.max(fenceLength, run.length + 1);
  const fence = '`'.repeat(fenceLength);
  const result = `${fence}json\n${raw}\n${fence}\n`;
  if (input === undefined) return `# ${heading}\n\n${result}`;
  return `# ${heading}\n\nComplete original request:\n\n${fence}json\n${input}\n${fence}\n\nComplete original native response (including limits and provenance):\n\n${result}`;
}
