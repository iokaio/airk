// SPDX-License-Identifier: Apache-2.0
// The skills of this release. Rust embeds the same file, so a guide on a page,
// in the CLI and in an installed skill is one text.
import release from '../../../crates/airk-core/src/skill_catalog/release/catalog.json';
import type { IconName } from './icons';

export type Skill = {
  name: string; title: string; group: string; recommended: boolean; summary: string; example: string;
  /** The complete procedure as Markdown, to use without an installation. */
  guide: string;
};
export const SKILLS: readonly Skill[] = release.skills;
export const RECOMMENDED: readonly string[] = SKILLS.filter(skill => skill.recommended).map(skill => skill.name);
export const skillOf = (name: string): Skill | undefined => SKILLS.find(skill => skill.name === name);
/** The groups in the order of the catalog. */
export const GROUPS: readonly { name: string; icon: IconName; skills: readonly Skill[] }[] = [...new Set(SKILLS.map(skill => skill.group))]
  .map((name, at) => ({ name, icon: (['search', 'branch', 'document'] as const)[at % 3]!, skills: SKILLS.filter(skill => skill.group === name) }));
