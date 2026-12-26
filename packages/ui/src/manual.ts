// SPDX-License-Identifier: Apache-2.0
// The installed manual as a reader sees it: sections, guides, commands and
// tools. The text comes from the native Help catalog, which the terminal and
// airk_help use too. This file adds only the order of the sections.
import { installedHelpScorer } from './helpSearch';

export type ManualSource = {
  version: string;
  topics: readonly { id: string; title: string; text: string }[];
  cliCommands: Readonly<Record<string, string | undefined>>;
  tools: readonly { name: string; description?: string; inputSchema?: unknown }[];
  presentation: { search: Parameters<typeof installedHelpScorer>[0] };
};
export type SectionId = 'getting-started' | 'indexing' | 'searching' | 'architecture' | 'requirements' | 'scripting' | 'mcp' | 'agents' | 'skills' | 'troubleshooting';
/** The first topic of a section is its guide and has the ID of the section. */
export const SECTIONS: readonly { id: SectionId; title: string; topics: readonly string[] }[] = [
  { id: 'getting-started', title: 'Getting started', topics: ['getting-started', 'installation', 'existing-vsix', 'portable', 'upgrades', 'portable-registration', 'upgrade-installer', 'upgrade-portable', 'upgrade-vsix', 'repair', 'uninstall-airk', 'privacy', 'about-ioka', 'join-the-community', 'about-inspiration'] },
  { id: 'indexing', title: 'Indexing', topics: ['indexing', 'index-exclude', 'folder-size', 'generated-files', 'ignore-files', 'index-watching', 'index-move', 'index-remove', 'groups'] },
  { id: 'searching', title: 'Searching', topics: ['searching', 'search-expressions', 'search-hide-files', 'search-file-types', 'search-citations', 'verify-outcomes'] },
  { id: 'architecture', title: 'Architecture', topics: ['architecture', 'map-change', 'map-rules'] },
  { id: 'requirements', title: 'Requirements', topics: ['requirements', 'read-document'] },
  { id: 'scripting', title: 'CLI and scripting', topics: ['scripting', 'moving-to-1-10'] },
  { id: 'mcp', title: 'MCP tools', topics: ['mcp', 'sharing'] },
  { id: 'agents', title: 'Agent setup', topics: ['agents', 'usage'] },
  { id: 'skills', title: 'Skills', topics: ['skills'] },
  { id: 'troubleshooting', title: 'Troubleshooting', topics: ['troubleshooting', 'ts-stale', 'ts-service-down', 'ts-not-indexed', 'ts-agent-no-tools', 'service', 'report-a-problem'] },
];

export type Article =
  | { kind: 'guide'; id: string; section: SectionId; title: string; summary: string; text: string }
  | { kind: 'command'; id: string; section: 'scripting'; title: string; summary: string; text: string }
  | { kind: 'tool'; id: string; section: 'mcp'; title: string; summary: string; schema: unknown };

export type Manual = {
  version: string;
  articles: readonly Article[];
  find(id: string): Article | null;
  /** The articles of one section: guides first, then the generated reference. */
  of(section: SectionId): readonly Article[];
  search(question: string): readonly Article[];
};

const firstLine = (text: string): string => text.split(/\r?\n/).find(line => line.trim() !== '' && !line.startsWith('#') && !line.startsWith('```')) ?? '';
export const commandId = (path: string): string => `command.${path.replaceAll(' ', '.')}`;
export const toolId = (name: string): string => `tool.${name}`;
/** What to type in a terminal to read the same article. */
export function terminalCommand(article: Article): string {
  return article.kind === 'command' ? `${article.title} --help` : article.kind === 'tool' ? `airk mcp describe ${article.title}` : `airk help ${article.id}`;
}
/** The article that a command such as `airk help indexing` in a text names. */
export function namedArticle(manual: Manual, code: string): Article | null {
  const words = /^airk help ([a-z][a-z0-9 -]*)$/.exec(code)?.[1];
  return words === undefined ? null : manual.find(words) ?? manual.find(commandId(words));
}

export function openManual(source: ManualSource): Manual {
  const topics = new Map(source.topics.map(topic => [topic.id, topic]));
  const guides = SECTIONS.flatMap(section => section.topics.flatMap((id): Article[] => {
    const topic = topics.get(id);
    return topic ? [{ kind: 'guide', id, section: section.id, title: topic.title, summary: firstLine(topic.text), text: topic.text }] : [];
  }));
  const commands = Object.entries(source.cliCommands).flatMap(([path, text]): Article[] =>
    path === '' || text === undefined ? [] : [{ kind: 'command', id: commandId(path), section: 'scripting', title: `airk ${path}`, summary: firstLine(text), text }]);
  const tools = source.tools.map((tool): Article => ({ kind: 'tool', id: toolId(tool.name), section: 'mcp', title: tool.name, summary: firstLine(tool.description ?? ''), schema: tool.inputSchema ?? null }));
  const articles = [...guides, ...commands, ...tools], byId = new Map(articles.map(article => [article.id, article]));
  return {
    version: source.version, articles,
    find: id => byId.get(id) ?? null,
    of: section => articles.filter(article => article.section === section),
    search(question) {
      const words = question.trim().toLowerCase().replace(/^airk\s+(help\s+)?/, '').replace(/\s+/g, ' ');
      if (words === '') return [];
      // An exact topic or command comes first, as in the terminal. A guide leads when both have the name.
      const exact = [byId.get(words), byId.get(commandId(words)), byId.get(toolId(words))].filter(article => article !== undefined);
      const score = installedHelpScorer(source.presentation.search, question);
      const scored = articles.filter(article => !exact.includes(article)).map((article, at) => ({ article, at,
        score: score({ id: article.id, title: article.title, text: article.kind === 'tool' ? article.summary : article.text }) * (article.kind === 'guide' ? 2 : 1) }))
        .filter(item => item.score > 0).sort((a, b) => b.score - a.score || a.at - b.at).slice(0, 20 - exact.length);
      return [...exact, ...scored.map(item => item.article)];
    },
  };
}
