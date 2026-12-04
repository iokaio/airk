// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const { build } = createRequire(new URL('../../admin/package.json',import.meta.url))('esbuild');
const output = await build({entryPoints:[fileURLToPath(new URL('../src/workbench/editorialReview.ts',import.meta.url))],
  bundle:true,platform:'node',format:'esm',write:false});
const {blankReview,editorialComponents,reviewNote} = await import('data:text/javascript;base64,'+Buffer.from(output.outputFiles[0].contents).toString('base64'));
const h=(tag,props,...children)=>({tag,props,children});
const {Review,ConversationMessage}=editorialComponents(h);

test('a recommendation retains both remedies and work, the named owner, the open approval and cited revision',()=>{
  const draft={...blankReview,subject:'Which contract applies?',firstTitle:'Use existing rule',firstText:'Filter marked rows.',
    firstWork:'Patch and retest.',secondTitle:'Change the rule',secondText:'Keep every row.',secondWork:'Update documentation.',
    owner:'Product owner',rationale:'Owner response pending.',revisions:'writer · hash A'};
  assert.equal(reviewNote('architecture',draft),[
    'Which contract applies?','Recommended remedy · Use existing rule','Filter marked rows.','Patch and retest.',
    'Alternative remedy · Change the rule','Keep every row.','Update documentation.','Decision owner · Product owner','Owner response pending.','writer · hash A',
  ].join('\n\n'));
});

test('wording drafts show the current text, replacement and evidence note as separate blocks',()=>{
  const tree=Review({flow:'wording',step:'draft',draft:{...blankReview,firstText:'Every format',secondText:'The contract for this format',rationale:'Other formats remain open'}});
  const blocks=tree.children[2].children;
  assert.deepEqual(blocks.map(block=>block.children.slice(0,2).map(child=>child.children[0])),[
    ['Current guide','Every format'],['Proposed wording','The contract for this format']]);
  assert.equal(tree.children[3].children.at(-1).children[0],'Other formats remain open');
});

test('the reply log contains exactly the native output and labels the speaker separately',()=>{
  const [speaker,log]=ConversationMessage('assistant','Two\nlines of observed output','Agent A').children;
  assert.deepEqual(speaker.children,['Agent A · agent statement']);
  assert.equal(log.props.role,'log');
  assert.deepEqual(log.children,['Two\nlines of observed output']);
});
