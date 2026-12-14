// SPDX-License-Identifier: Apache-2.0
import { useState } from 'preact/hooks';
import { createCaseReview } from '../../ui/src/workbench/caseScreen';
import { ProjectRunActivity, readRecordedTrail, type RecordedSession } from './ProjectRunActivity';
import { reviewHost } from './reviewHost';
import { currentSession } from './session';

const BoundCaseReview = createCaseReview(reviewHost);

export function CaseReview({ active, ...props }: Omit<Parameters<typeof BoundCaseReview>[0], 'witnessedRuns'> & { active?: boolean }) {
  const [selection, setSelection] = useState<RecordedSession>();
  const selected = selection && props.project.members.find(member => member.id === selection.index && member.roots.length);
  return <>
    <ProjectRunActivity project={props.project} chooseSession={setSelection} visible={active} />
    {selection && selected && <>
      <p role="status">Finding witnessed runs in the selected session under {selected.name}.</p>
      <BoundCaseReview key={selection.index + '/' + selection.id} {...props} active={active} witnessedRuns={{
        session: selection.id,
        index: selection.index,
        async read(binding, cursor) {
          if (!active || binding.project !== props.project.id || binding.index !== selection.index || binding.session !== selection.id) {
            throw Error('Choose a current recorded session.');
          }
          const session = currentSession();
          const { trail } = await readRecordedTrail(props.project, selection, { kinds: ['case_witness'], cursor });
          if (session !== currentSession()) throw Error('The connection changed. Find recorded sessions again.');
          return trail.result;
        },
      }}/>
    </>}
  </>;
}
