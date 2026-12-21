// SPDX-License-Identifier: Apache-2.0
// The personal skills of one client: the four requests, and the words for what
// they answer. AIRK looks at files only. It never starts, contacts or looks for
// a client, so nothing here says what a client does.
import type { SkillClient, SkillComparison, SkillInventory, SkillOperation, SkillResult, SkillReview } from '../../../contracts-gen/i3';
import { isUnconfirmedChange } from '../api';
import { visibleText } from '../helpText';
import type { DraftId, Sendable } from '../kept';
import { pageHost, type SkillCalls } from '../pageHost';
import { skillOf } from '../skillCatalog';
import { pickReply, rec, str, type Reply } from './native';
import { plural } from './parts';

export type { SkillClient, SkillComparison, SkillInventory, SkillOperation, SkillResult, SkillReview };
export type Row = SkillInventory['skills'][number];
export type Action = SkillOperation['action'];
type Destination = SkillInventory['destination'];
/** One personal folder: a client's own, or the one that several clients read. */
export type Folder = { client: SkillClient; shared: boolean };
/** `from` is where Cancel leads, and `opener` the id of the button that asked. A second review of the same thing has another `turn`. */
export type SkillsView = { name: 'skills' } | { name: 'skill-review'; asked: SkillOperation; from: 'list' | 'skills'; opener: string; turn: number };

/** How a person finds a skill in each client, as its maker documents it. The generated type names every client. */
export const CLIENTS: Readonly<Record<SkillClient, { label: string; look: string; mark: '$' | '/'; /** It reads the shared folder besides its own. */ shares: boolean }>> = {
  codex: { label: 'Codex', look: 'check /skills', mark: '$', shares: false },
  claude: { label: 'Claude Code', look: 'check /skills', mark: '/', shares: false },
  vscode: { label: 'VS Code', look: 'type / to see the skills', mark: '/', shares: true },
  copilot: { label: 'Copilot CLI', look: 'check /skills list', mark: '/', shares: true },
  grok: { label: 'Grok CLI', look: 'type / in the terminal to see the skills', mark: '/', shares: true },
  antigravity: { label: 'Antigravity CLI', look: 'type / to see the skills', mark: '/', shares: true },
};
export const CLIENT_IDS = Object.keys(CLIENTS) as SkillClient[];
export const titleOf = (name: string): string => skillOf(name)?.title ?? visibleText(name);
export const titlesOf = (names: readonly string[]): string => names.map(titleOf).join(', ');
export const command = (words: string, { client, shared }: Folder, more = ''): string => `airk skills ${words} ${client}${more}${shared ? ' --shared' : ''}`;

/** The service explains its own refusals, so its words are shown. */
async function ask<T>(request: keyof SkillCalls, body: object, doing: string, holds: string, signal?: AbortSignal): Promise<Reply<T>> {
  const reply = await pageHost().skills![request](body, signal);
  const refused = reply.kind === 'failed' ? rec(reply.envelope.error.native) : null, said = str(refused?.message);
  if (reply.kind === 'failed' && said !== null) return { ok: false, failure: { code: reply.envelope.error.code, message: visibleText(said), unknown: isUnconfirmedChange(reply) } };
  return pickReply(reply, doing, result => Array.isArray(result[holds]) && rec(result.destination) ? result as unknown as T : null);
}
export const listSkills = ({ client, shared }: Folder, signal?: AbortSignal): Promise<Reply<SkillInventory>> =>
  ask('list', { client, shared }, `reading the skills for ${CLIENTS[client].label}`, 'skills', signal);
export const previewSkills = (asked: SkillOperation, signal?: AbortSignal): Promise<Reply<SkillReview>> =>
  ask('preview', asked, `reviewing the skills for ${CLIENTS[asked.client].label}`, 'changes', signal);
export const compareSkill = ({ client, shared }: Folder, name: string, signal?: AbortSignal): Promise<Reply<SkillComparison>> =>
  ask('compare', { client, shared, name }, `reading the files of ${titleOf(name)}`, 'files', signal);

const DOING: Record<Action, string> = { install: 'installing', update: 'updating', remove: 'removing' };
export const writes = ({ counts }: SkillReview): number => counts.install + counts.update + counts.remove;
/** `result` is the answer of the service. When that was lost, `found` is what stands in the folder. */
type SkillEvidence = { state: 'done' | 'running'; result: SkillResult | null; found: SkillInventory | null };
export type Ended = SkillEvidence & { assessment: ReturnType<typeof assessSkills> };

/** The review and the latest evidence must agree before Admin reports completion. */
function assessSkills(review: SkillReview, { state, result, found }: SkillEvidence) {
  const evidence = result ?? found;
  const verified = evidence?.checks.files === 'verified';
  const left = evidence?.left_behind ?? [];
  const inventory = new Map(found?.skills.map(row => [row.name, row]));
  const observed = found ? review.changes.map(({ plan, skill }) => ({ plan, skill, found: inventory.get(skill.name) })) : [];
  const kept = observed.filter(row => row.plan === 'kept');
  const open = observed.filter(({ plan, found: row }) => {
    if (plan === 'kept' || plan === 'unchanged') return false;
    return review.action === 'remove' ? (row?.state ?? 'missing') !== 'missing' : row?.state !== 'current' || !row.managed;
  });
  const unsupportedWrite = result?.results.some(row =>
    (row.outcome === 'installed' || row.outcome === 'updated') && !verifiedWrite(row)) ?? false;
  const complete = state === 'done' && verified && left.length === 0 && (result
    ? result.complete && !unsupportedWrite && result.counts.kept === 0
    : found !== null && kept.length === 0 && open.length === 0);
  return { complete, verified, left, observed, kept, open };
}

export function verifiedWrite(row: SkillResult['results'][number]): boolean {
  return row.skill.state === 'current' && row.skill.managed && !row.error;
}

/** A failed or unconfirmed write is never included in the installed or updated count. */
export function verifiedWrites(result: SkillResult, outcome: 'installed' | 'updated'): number {
  return result.results.filter(row => row.outcome === outcome && verifiedWrite(row)).length;
}

export function skillUncertainty(verified: boolean, left: readonly string[]): string {
  return [!verified && 'AIRK could not verify that every change is durable.', ...left.map(path => 'A staging folder remains at ' + visibleText(path) + '.')]
    .filter(Boolean).join(' ');
}
function assessed(review: SkillReview, evidence: SkillEvidence): Ended {
  return { ...evidence, assessment: assessSkills(review, evidence) };
}

/** The reviewed change. It is sent once. After a lost answer the folder is read, and that says whether the change is there. */
export function changing(asked: SkillOperation, review: SkillReview, confirm: string | null, draft: DraftId | null): Sendable<Ended> {
  const { client } = asked, doing = `${DOING[review.action]} ${plural(writes(review), 'skill')} for ${CLIENTS[client].label}`;
  return { doing, draft,
    async send() {
      const reply = await ask<SkillResult>('apply', { ...asked, request_id: review.request_id, confirm }, doing, 'results');
      return reply.ok ? { ok: true, value: assessed(review, { state: 'done', result: reply.value, found: null }) } : reply;
    },
    async check() {
      const reply = await listSkills({ client, shared: asked.shared === true });
      if (!reply.ok) return { ok: false, failure: { ...reply.failure, unknown: true } };
      const found = reply.value;
      return { ok: true, value: assessed(review, { state: found.running ? 'running' : 'done', result: null, found }) };
    },
    undone(value) {
      const { complete, verified, left, kept, open } = value.assessment;
      if (complete) return null;
      const details = value.result ? [
        totals(value.result),
        ...value.result.results.flatMap(row => [
          ...row.outcome === 'kept' ? [titleOf(row.skill.name) + ' was left alone: ' + stateText(row.skill)] : [],
          ...row.error?.code === 'skill_not_durable' ? [visibleText(row.error.message).replace(/\.$/, '')] : [],
        ]),
      ].filter(Boolean).join('. ') : [
        ...kept.map(({ skill, found }) => titleOf(skill.name) + ' was left alone' + (found ? ': ' + stateText(found) : '')),
        ...open.map(({ skill, found }) => titleOf(skill.name) + ': ' + (found ? stateText(found) : 'not found')),
      ].join('. ');
      const uncertainty = skillUncertainty(verified, left);
      return [details && details + '.', uncertainty, 'Agent setup shows the state of each skill.'].filter(Boolean).join(' ');
    } };
}

/** "3 installed, 1 failed" */
export function totals(result: SkillResult): string {
  const { counts } = result;
  const words: readonly [number, string][] = [[verifiedWrites(result, 'installed'), 'installed'], [verifiedWrites(result, 'updated'), 'updated'], [counts.removed, 'removed'], [counts.unchanged, 'unchanged'], [counts.kept, 'left alone'], [counts.failed, 'failed'], [counts.pending, 'not attempted']];
  return words.filter(([count]) => count > 0).map(([count, word]) => `${count} ${word}`).join(', ');
}

/** The state of a skill, as `airk skills list --client` says it. */
export function stateText({ state, reason, managed, installed_release, files }: Row): string {
  const release = visibleText(installed_release ?? 'unknown');
  const words = state === 'missing' ? 'not installed'
    : state === 'current' ? managed ? 'installed' : 'the same files, not installed by AIRK'
    : state === 'older' ? `from the earlier AIRK ${release}`
    : state === 'modified' ? 'changed after AIRK installed it'
    : reason === 'linked' ? 'a link, which AIRK does not follow'
    : reason === 'unreadable' ? 'cannot be read completely'
    : reason === 'writable_by_others' ? 'another account can change it, so AIRK leaves it alone'
    : reason === 'not_a_folder' ? 'something else has this name'
    : reason === 'receipt_unreadable' ? 'AIRK cannot read its record of this copy'
    : reason === 'newer_release' ? `from the newer AIRK ${release}`
    : reason === 'not_in_release' ? `from AIRK ${release}, and not a skill of this release`
    : 'a folder that AIRK did not install';
  const SHOWN = 5, list = files.slice(0, SHOWN).map(file => `${visibleText(file.path)} ${file.state}`).join(', ');
  return list === '' ? words : `${words} (${list}${files.length > SHOWN ? ` and ${files.length - SHOWN} more` : ''})`;
}
/** The same as a sentence of its own. */
export const stateSentence = (row: Row): string => { const words = stateText(row); return `${words[0]!.toUpperCase()}${words.slice(1)}.`; };
/** Why a review leaves this skill alone. */
export const keptText = (action: Action, row: Row): string => stateText(row) + (action === 'install' && row.state === 'older' ? '. An update replaces it' : '');

/** Why the folder is where it is, and who else reads it. */
export function folderFacts({ client, shared, chosen_by, exists, readers, not_checked }: Destination): string[] {
  const { label } = CLIENTS[client], others = readers.filter(reader => reader !== client).map(reader => CLIENTS[reader].label);
  return [
    ...exists ? [] : ['This folder does not exist yet.'],
    ...chosen_by === 'default' ? [] : [`${chosen_by} names this folder.`],
    others.length > 0 ? `Also read by ${others.join(', ')}. Other programs may read it too.` : 'Other programs may read this folder too.',
    ...client === 'codex' && shared ? ['Codex always uses this shared folder.'] : [],
    ...not_checked.map(other => `${label} also reads ${visibleText(other)}. AIRK did not look there, and a second copy can be in it.`),
  ];
}
export const otherCopies = (client: SkillClient, rows: readonly Row[]): string[] => rows.flatMap(row => row.other_copies.map(copy =>
  `${titleOf(row.name)} is also in ${visibleText(copy.path)}. ${CLIENTS[client].label} ${copy.wins === 'this' ? 'uses the copy in the folder above' : copy.wins === 'other' ? 'uses that copy instead' : 'does not say which copy it uses'}.`));
