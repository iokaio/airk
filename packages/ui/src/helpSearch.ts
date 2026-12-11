// SPDX-License-Identifier: Apache-2.0
// Filtering the installed library does not change the native question ranking.
import { blocks } from './helpMarkdown';

const FILLER = new Set([
  'a', 'am', 'an', 'and', 'are', 'as', 'at', 'be', 'by', 'can', 'could', 'do', 'does', 'for', 'from',
  'have', 'how', 'i', 'if', 'in', 'is', 'it', 'its', 'me', 'my', 'of', 'on', 'or', 'please', 'should',
  'that', 'the', 'this', 'to', 'was', 'we', 'what', 'when', 'where', 'which', 'who', 'will', 'with',
  'would', 'you', 'your',
]);

function words(text: string): string[] {
  return text.normalize('NFC').toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
}

function containsPhrase(haystack: string[], query: string[]): boolean {
  return haystack.some((_, offset) =>
    offset + query.length <= haystack.length && query.every((word, index) => haystack[offset + index] === word));
}

export function helpScore(topic: { id: string; title: string; aliases: readonly string[]; body: string }, query: string): number {
  const terms = [...new Set(words(query).filter(word => !FILLER.has(word)))];
  if (!terms.length) return 0;
  if (topic.id === query.trim().toLowerCase()) return 80;

  const titleWords = words(topic.title);
  const aliasPhrases = topic.aliases.map(words);
  const title = new Set(titleWords), aliases = new Set(aliasPhrases.flat()), body = new Set(words(topic.body));
  const weights = terms.map(term => title.has(term) ? 8 : aliases.has(term) ? 6 : body.has(term) ? 1 : 0);
  if (weights.filter(weight => weight > 0).length < Math.min(3, terms.length)) return 0;
  const titlePhrase = containsPhrase(titleWords, terms) ? 24 : 0;
  const aliasPhrase = aliasPhrases.some(phrase => containsPhrase(phrase, terms)) ? 16 : 0;
  return titlePhrase + aliasPhrase + weights.reduce<number>((sum, weight) => sum + weight, 0);
}

const SENTENCES = new Intl.Segmenter('en', { granularity: 'sentence' });
const TECHNICAL = /[`{}<>]|--[A-Za-z]|\b[A-Za-z0-9]+_[A-Za-z0-9_]*\b|\b[A-Fa-f0-9]{16,}\b|\bX-AIRK-[A-Za-z]+\b|\b(?:FOLDER|INDEX|NAME|PATH|TOKEN|PROJECT|ROOT|FILE)\b|\b(?:file|https?):|\bairk(?:ctl|svc)?\s+[a-z][a-z-]+/u;

/** Take a readable sentence from an article paragraph. Leave commands, code and selectors in the article. */
export function helpExcerpt(source: string, topicKeys: ReadonlySet<string>): string | undefined {
  for (const block of blocks(source)) {
    if (block.kind !== 'para') continue;
    for (const { segment } of SENTENCES.segment(block.text)) {
      const sentence = segment.replace(/\*\*/g, '').replace(/\s+/g, ' ').trim();
      const keys = sentence.toLowerCase().match(/\b[a-z][a-z0-9]*(?:-[a-z0-9]+)+\b/g) ?? [];
      if (sentence.length >= 24 && sentence.length <= 180 && /[.!?]$/.test(sentence)
        && !TECHNICAL.test(sentence) && !keys.some(key => topicKeys.has(key))) return sentence;
    }
  }
  return undefined;
}
