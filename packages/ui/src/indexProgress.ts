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
  semanticUnits?: number;
  verified?: number;
  captured?: number;
  extracted?: number;
  total?: number;
};

/** Present the observed job's own work; semantic work reads retained inputs, not source files. */
export function workProgressDisplay(work: ProgressMetrics, kind?: string, state?: string) {
    const semantic = kind === 'vectors';
    const phases: Record<string,string> = { starting:'Starting worker', discovering:'Discovering source files', extracting:'Extracting source files',
        preparing:'Preparing index changes', publishing:'Publishing index changes', embedding:'Building vectors', verifying:'Verifying retained data',
        recovering:'Recovering captured work', retiring:'Cleaning up owned index state', finished:'Work finished' };
    if (semantic) {
        phases.preparing = 'Preparing semantic index batch';
        phases.publishing = 'Publishing semantic index batch';
    }
    const cleanup=work.phase==='retiring';
    if(cleanup)phases.retiring=work.publications!==undefined&&work.publications>0?'Cleaning up after publication':'Cleaning up retained index data';
    if(work.phase==='finished')phases.finished=state==='failed'?'Attempt failed':state==='canceled'?'Attempt canceled':state==='succeeded'?'Latest attempt completed':'Finishing this attempt';
    const stages = semantic ? [['embedding','Prepare & build'],['publishing','Publish'],['retiring','Clean up']]
        : [['discovering','Discover'],['extracting','Extract'],['preparing','Prepare'],['publishing','Publish'],['embedding','Semantic'],['retiring','Clean up']];
    const activePhase = semantic && work.phase === 'preparing' ? 'embedding' : work.phase;
    const metrics: readonly (readonly [string,number | undefined])[] = semantic
        ? [['Files committed this attempt',work.committed],['Batches published this attempt',work.publications]]
        : cleanup ? [['Work items committed this attempt',work.committed],['Batches published this attempt',work.publications]]
        : ['inspect','plan_inspect','recover','verify'].includes(kind??'') ? [['Retained objects verified',work.verified],['Batches published this attempt',work.publications]]
        : kind==='model_setup' ? []
        : [['Captured files',work.captured],['Newly extracted',work.extracted],['Index transactions published',work.publications],['Total eligible files',work.total]];
    return { semantic, metrics, details: semantic ? [['Semantic units', work.semanticUnits]] as const : [], stages:stages.map(([phase,label])=>({phase,label,active:work.current&&activePhase===phase})),
        title:kind==='model_setup'&&state==='running'?'Preparing offline model':work.phase?phases[work.phase]??work.phase:'Progress not observed',
        explanation:cleanup?'AIRK is removing obsolete index data. Published results remain separate from this cleanup phase. Capture and extraction counters do not measure cleanup.':semantic?'This job builds semantic search from already indexed content. Preparation includes vectors and search structures; progress can advance before a batch is published. Completed units are reported at batch boundaries and can include retained work from earlier attempts.':undefined };
}

type ObservationRecord = Record<string, unknown>;
const record = (value: unknown): ObservationRecord | undefined => value !== null && typeof value === 'object'
  && !Array.isArray(value) ? value as ObservationRecord : undefined;

function unsignedCount(value: unknown): number | undefined {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : undefined;
}

function activityTime(observed: unknown, elapsed: unknown): string {
  const clock = unsignedCount(observed), duration = unsignedCount(elapsed);
  if (clock === undefined || duration === undefined || clock < duration) return 'not yet reported';
  const time = new Date(clock - duration);
  return Number.isFinite(time.getTime()) ? time.toISOString().slice(11, 19) + ' UTC' : 'not yet reported';
}

/** Use live counts only with the sampled running vector job, never a pending job or persisted counters. */
export function vectorBuildDisplay(value: unknown): { headline: string; semanticUnits?: number; files?: { done: number; total: number } } | undefined {
  const result = record(value);
  const observation = record(result?.observation);
  const job = record(observation?.job);
  const pending = record(result?.pending_job);
  const running = job?.kind === 'vectors' && job.state === 'running';
  if (!running && (job?.state === 'running' || pending?.kind !== 'vectors' || pending.state !== 'running')) return undefined;

  const progress = running ? record(observation?.progress) : undefined;
  const counts = running ? record(result?.vector_counts) : undefined;
  const done = unsignedCount(counts?.vector_completed_files);
  const total = unsignedCount(counts?.vector_selected_files);
  const validCounts = done !== undefined && total !== undefined && total > 0 && done <= total;
  return {
    headline: validCounts ? 'Vectors: ' + done + ' of ' + total + ' files'
      : 'Building vectors · started ' + activityTime(observation?.observed_unix_ms ?? result?.observed_unix_ms, progress?.elapsed_ms)
        + ' · last activity ' + activityTime(observation?.observed_unix_ms ?? result?.observed_unix_ms, progress?.last_advance_age_ms),
    semanticUnits: unsignedCount(progress?.completed_semantic_units),
    ...(validCounts ? { files: { done, total } } : {}),
  };
}
