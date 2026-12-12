// SPDX-License-Identifier: Apache-2.0
// The native Help emitter owns the installed search data and display excerpts.
type SearchRules = {
  stopWords: readonly string[];
  stemSuffixes: readonly string[];
  minimumStemBytes: number;
  aliases: Readonly<Record<string, readonly string[] | undefined>>;
};
type Guide = { id: string; title: string; text: string };

const utf8 = new TextEncoder();

function terms(text: string, rules: SearchRules, stopWords: ReadonlySet<string>): string[] {
  return (text.match(/[\p{L}\p{N}_]+/gu) ?? []).map(word => word.toLowerCase())
    .filter(word => !stopWords.has(word))
    .map(word => {
      const suffix = rules.stemSuffixes.find(ending => word.endsWith(ending)
        && utf8.encode(word.slice(0, -ending.length)).length >= rules.minimumStemBytes);
      return suffix === undefined ? word : word.slice(0, -suffix.length);
    });
}

function containsPhrase(haystack: string[], query: string[]): boolean {
  return haystack.some((_, offset) =>
    offset + query.length <= haystack.length && query.every((word, index) => haystack[offset + index] === word));
}

export function installedHelpScorer(rules: SearchRules, question: string): (guide: Guide) => number {
  const stop = new Set(rules.stopWords);
  const query = terms(question, rules, stop);
  const unique = [...new Set(query)];
  return guide => {
    if (!unique.length) return 0;
    const titleWords = terms(guide.title, rules, stop);
    const aliasPhrases = (rules.aliases[guide.id] ?? []).map(alias => terms(alias, rules, stop));
    const title = new Set(titleWords), aliases = new Set(aliasPhrases.flat()), body = new Set(terms(guide.text, rules, stop));
    const weights = unique.map(term => title.has(term) ? 8 : aliases.has(term) ? 6 : body.has(term) ? 1 : 0);
    if (weights.filter(weight => weight > 0).length < Math.min(3, unique.length)) return 0;
    const titlePhrase = containsPhrase(titleWords, query) ? 24 : 0;
    const aliasPhrase = aliasPhrases.some(phrase => containsPhrase(phrase, query)) ? 16 : 0;
    return titlePhrase + aliasPhrase + weights.reduce<number>((sum, weight) => sum + weight, 0);
  };
}

type PublishedHelp = {
  version: string;
  topics: readonly Guide[];
  presentation?: { previews: Readonly<Record<string, string | undefined>> };
};

export function helpExcerpt(release: PublishedHelp, version: string, id: string, text: string | undefined): string | undefined {
  if (release.version !== version || text === undefined || release.topics.find(topic => topic.id === id)?.text !== text) return;
  return Object.hasOwn(release.presentation?.previews ?? {}, id) ? release.presentation?.previews[id] : undefined;
}
