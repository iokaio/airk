// SPDX-License-Identifier: Apache-2.0
// The guides of the AIRK skills in Help. A guide is text of this release, so a
// person can use it in any client without an installation.
import type { ComponentChildren, JSX } from 'preact';
import { pathOf, topicPath } from '../address';
import { Icon } from '../icons';
import { Command, CopyButton, Pill } from '../manage/parts';
import { Link, type Go } from '../navigation';
import { GROUPS, type Skill } from '../skillCatalog';

/** What a person gives to a client that has a terminal. The CLI prints the whole guide. */
export const guidePrompt = (skill: Skill): string => `Run \`airk skills show ${skill.name} --guide\` and follow that guide. ${skill.example}`;

/** `children` is the guide without its first heading. */
export function SkillGuide({ skill, go, children }: { skill: Skill; go: Go; children: ComponentChildren }): JSX.Element {
  return <>
    <nav class="crumbs" aria-label="Location"><Link to={pathOf('help')} go={go}>Help</Link><span aria-hidden="true">/</span><Link to={topicPath('skills')} go={go}>Skills</Link><span aria-hidden="true">/</span><span>{skill.group}</span></nav>
    <article class="card">
      <div class="section-head"><h2 tabIndex={-1}>{skill.title}</h2><Pill tone="quiet">Use without installing</Pill></div>
      {children}
      <div class="part"><h3>Use it once</h3><p>Give this to a coding agent that has a terminal, or copy the whole guide into your client:</p><Command>{guidePrompt(skill)}</Command></div>
      <footer class="card-row"><CopyButton text={skill.guide} label="Copy guide" /><span class="grow" /><Link to={pathOf('agents')} go={go}>Install skills in Agent setup</Link><Link to={topicPath('skills')} go={go} look="button"><span>View all skills</span></Link></footer>
    </article>
  </>;
}

/** Every guide of this release, below the page about skills. */
export const SkillGuides = ({ go }: { go: Go }): JSX.Element => <>{GROUPS.map(group => <section key={group.name}><h2>{group.name}</h2>
  <ul class="card questions">{group.skills.map(skill => <li key={skill.name}><Link to={topicPath(skill.name)} go={go}><strong>{skill.title}</strong><span class="muted grow">{skill.summary}</span><Icon name="next" /></Link></li>)}</ul></section>)}</>;
