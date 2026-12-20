// SPDX-License-Identifier: Apache-2.0
// Presentation of a sampled job. The caller has already bound the read to its index.

/** Count the files observed in a text indexing attempt. */
export function textIndexCounts(done: number | undefined, total: number | undefined): string | undefined {
    return done !== undefined && total !== undefined
        ? done.toLocaleString('en-US') + ' of ' + total.toLocaleString('en-US') : undefined;
}

type ProgressMetrics = {
  current: boolean;
  phase?: string;
  committed?: number;
  publications?: number;
  verified?: number;
  captured?: number;
  extracted?: number;
  total?: number;
};

/** Present the observed job and its reported progress. */
export function workProgressDisplay(work: ProgressMetrics, kind?: string, state?: string) {
    const phases: Record<string,string> = { starting:'Starting worker', discovering:'Discovering source files', extracting:'Extracting source files',
        preparing:'Preparing index changes', publishing:'Publishing index changes', verifying:'Verifying retained data',
        recovering:'Recovering captured work', retiring:'Cleaning up owned index state', finished:'Work finished' };
    const cleanup=work.phase==='retiring';
    if(cleanup)phases.retiring=work.publications!==undefined&&work.publications>0?'Cleaning up after publication':'Cleaning up retained index data';
    if(work.phase==='finished')phases.finished=state==='failed'?'Attempt failed':state==='canceled'?'Attempt canceled':state==='succeeded'?'Latest attempt completed':'Finishing this attempt';
    const stages = [['discovering','Discover'],['extracting','Extract'],['preparing','Prepare'],['publishing','Publish'],['retiring','Clean up']];
    const metrics: readonly (readonly [string, number | undefined])[] = cleanup ? [['Work items committed this attempt',work.committed],['Batches published this attempt',work.publications]]
        : ['inspect','plan_inspect','recover','verify'].includes(kind??'') ? [['Retained objects verified',work.verified],['Batches published this attempt',work.publications]]
        : [['Captured files',work.captured],['Newly extracted',work.extracted],['Index transactions published',work.publications],['Total eligible files',work.total]];
    return {
        metrics,
        stages: stages.map(([phase, label]) => ({ phase, label, active: work.current && work.phase === phase })),
        title: work.phase ? phases[work.phase] ?? work.phase : 'Progress not observed',
        explanation: cleanup ? 'AIRK is removing obsolete index data. Published results remain separate from this cleanup phase. Capture and extraction counters do not measure cleanup.' : undefined,
    };
}