// SPDX-License-Identifier: Apache-2.0
import manifest from '../../generated/help-manifest.json';
import { blocks } from '../helpMarkdown';

type Instruction = { name: string; text: string };

function paragraphsByHeading(body: string): Instruction[] {
  const parsed = blocks(body);
  return parsed.flatMap((block, index) => {
    const paragraph = parsed[index + 1];
    return block.kind === 'heading' && block.level === 3 && paragraph?.kind === 'para'
      ? [{ name: block.text, text: paragraph.text }]
      : [];
  });
}

const byId = (id: string) => manifest.topics.find(topic => topic.id === id);
export const baseInstruction = paragraphsByHeading(byId('workbench-instructions')?.body ?? '')
  .find(row => row.name === 'Inspect the base instruction')?.text ?? '';

export const activityInstructions: readonly Instruction[] = [
  ...paragraphsByHeading(byId('workbench-activity-skills')?.body ?? ''),
  ...manifest.topics.flatMap(topic => {
    if (!topic.id.startsWith('workbench-')) return [];
    const skill = paragraphsByHeading(topic.body).find(row => row.name === 'Activity instruction');
    return skill ? [{
      name: topic.id === 'workbench-workspaces' ? 'Projects' : topic.id.slice('workbench-'.length).replaceAll('-', ' ').replace(/^./, first => first.toUpperCase()),
      text: skill.text,
    }] : [];
  }),
];

export function visibleInstruction(base: boolean, activity: Instruction | undefined): Instruction | null {
  const blocks = [base && baseInstruction, activity?.text].filter(Boolean);
  if (!blocks.length) return null;
  return { name: activity?.name ?? 'Base instruction', text: blocks.join('\n\n') };
}
