// SPDX-License-Identifier: Apache-2.0
import { useState } from 'preact/hooks';
import { recordScope } from './recordReads';
import { createCaseReview } from '../../ui/src/workbench/caseScreen';
import { ProjectRunActivity, readRecordedTrail, type RecordedSession } from './ProjectRunActivity';
import { reviewHost } from './reviewHost';
import { currentSession } from './session';

const BoundCaseReview = createCaseReview(reviewHost);

export function CaseReview({ active, findDecisions, ...props }: Omit<Parameters<typeof BoundCaseReview>[0], 'witnessedRuns'> & {
  active?: boolean; findDecisions?(): void;
}) {
  const [selection, setSelection] = useState<RecordedSession & { admission: string }>();
  const [visited, retainSession] = useState<RecordedSession[]>([]);
  const admission = recordScope(props.project);
  const sessionKey = (row: RecordedSession) => row.index + '/' + row.id;
  function selectSession(next: RecordedSession) {
    setSelection({ ...next, admission });
    retainSession(previous => previous.some(row => sessionKey(row) === sessionKey(next)) ? previous : [...previous, next]);
  }
  return <>
    {findDecisions && <button type="button" onClick={findDecisions}>Find saved decisions</button>}
    <ProjectRunActivity project={props.project} chooseSession={selectSession} visible={active} />
    {visited.map(row => {
      const folder = props.project.members.find(member => member.id === row.index && member.roots.length);
      const selected = !!active && !!selection && sessionKey(selection) === sessionKey(row);
      const admitted = !!folder && selection?.admission === admission;
      return <div key={sessionKey(row)} hidden={!selected}>
        {admitted && folder && <p role="status">Finding witnessed runs in the selected session under {folder.name}.</p>}
        <BoundCaseReview {...props} active={selected} witnessedRuns={{
          session: row.id, index: row.index, admitted,
          async read(binding, cursor) {
            if (!selected || !admitted || binding.project !== props.project.id || binding.index !== row.index || binding.session !== row.id) {
              throw Error('Choose a current recorded session.');
            }
            const session = currentSession();
            const { trail } = await readRecordedTrail(props.project, row, { kinds: ['case_witness'], cursor });
            if (session !== currentSession()) throw Error('The connection changed. Find recorded sessions again.');
            return trail.result;
          },
        }}/>
      </div>;
    })}
  </>;
}
