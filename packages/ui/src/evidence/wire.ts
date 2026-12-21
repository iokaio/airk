// SPDX-License-Identifier: Apache-2.0
// The types of the evidence reads. The contract has one Rust owner, airk-core, and
// packages/contracts-gen/evidence.ts is generated from it. This file re-exports the
// generated types, states what a view leaves out of a request, and holds the types
// of the change map until T11 generates them too.
import type {
  CitedSource, ClaimBasis, ClaimGap, EvidenceCitation, EvidenceOperation as ServedOperation, EvidenceReadReply as ServedReply,
  EvidenceReadRequest as ServedRequest, EvidenceResult as ServedResult, LocationTreeInput, LocationTreeRequest as ServedTreeRequest,
  ReadInput as ServedReadInput, ReadOutput, Relation, RelationTarget, ResultFilters, ResultOrder, ResultTotal, RuleRef, Subject,
} from '../../../contracts-gen/evidence';

export type {
  CitedSource, Claim, ClaimBasis, ClaimGap, CoverageGap, DocumentExcerpt, DocumentLocation, DocumentReply, EvidenceBase, EvidenceCitation,
  FailureCode, FolderFreshness, FolderRefresh, FreshnessReason, HitKind, IndexFreshness, Location, LocationInclude, LocationMode,
  LocationRequest, LocationRow, LocationSelector, LocationTreeReply, MatchMode, ProfileFocus, ProfileReply, ProfileRequest, Property,
  ReadContext, ReadOutput, ReadStatus, Relation, RelationTarget, ResultCategory, ResultFilters, ResultOrder, ResultTotal, RuleRef, SearchInput,
  SearchOutput, SearchResult, SourceCheckState, Statement, Subject, SubjectKind, UnavailableKind,
} from '../../../contracts-gen/evidence';

export type CodeRead = Extract<ReadOutput, { kind: 'code' }>;
/** A view names only the detail it wants. The service reads an absent member as its default. */
export type ReadInput = Pick<ServedReadInput, 'path'> & Partial<ServedReadInput>;

/** What a view leaves out. The host adds the first two, and without `limits` the service takes its own. */
type HostMembers = 'usage_client' | 'read_attempt' | 'limits';
export type EvidenceReadRequest = Omit<ServedRequest, HostMembers | 'operation'> & { operation: EvidenceOperation };
export type LocationTreeRequest = Omit<ServedTreeRequest, HostMembers | 'input'> & {
  input: Omit<LocationTreeInput, 'parent'> & Partial<Pick<LocationTreeInput, 'parent'>>;
};

export type EvidenceOperation =
  | Exclude<ServedOperation, { op: 'read' }>
  | { op: 'read'; input: ReadInput }
  | { op: 'map'; input: ChangeMapRequest };
export type EvidenceResult = ServedResult | { op: 'map'; output: ChangeMapReply };
export type EvidenceReadReply = Omit<ServedReply, 'result'> & { result: EvidenceResult };

// PROVISIONAL from here on: `map` is not served yet. T11 generates these types, and
// then this part goes. Names and fields are those of
// docs/campaigns/trim/t06-t11-read-contract.md.
export type RelationshipFocus = 'callers' | 'callees' | 'tests' | 'contracts' | 'consumers' | 'trace';
export type ChangeSubject = { kind: 'target'; target: string } | { kind: 'change'; change: string };
export type ChangeMapRequest = {
  subject: ChangeSubject; focus: RelationshipFocus | null; filters: ResultFilters; order: ResultOrder; limit: number;
};
export type ChangeRole = 'edit_site' | 'requirement' | 'test' | 'possible_consumer' | 'compatibility';
export type Support =
  | 'definition' | 'assignment' | 'call' | 'read' | 'import' | 'reference' | 'source_check'
  | 'documented_definition' | 'candidate' | 'shared_field' | 'missing';
export type MissingKind =
  | 'definition' | 'unique_definition' | 'target_end' | 'consumer' | 'end_to_end_test' | 'test' | 'assertion'
  | 'requirement' | 'binding' | 'condition' | 'trace_step' | 'coverage';
export type ResolvingCheck =
  | 'qualify_target' | 'widen_selection' | 'consumer_check' | 'end_to_end_test' | 'test_assertion'
  | 'requirement_review' | 'read_test' | 'read_source' | 'narrow_request';
export type MissingEvidence = { gap: ClaimGap; evidence: MissingKind; check: ResolvingCheck };
export type Relationship = {
  role: ChangeRole; support: Support; basis: ClaimBasis; subject: Subject; relation: Relation; target: RelationTarget;
  condition: string | null; rule: RuleRef; citations: EvidenceCitation[]; target_citations: EvidenceCitation[];
  missing: MissingEvidence[];
};
export type ChangeMapReply = {
  schema: string; targets: Subject[]; relationships: Relationship[]; total: ResultTotal; missing: MissingEvidence[];
  filtered: { hidden: number; roles: ChangeRole[] }; rules: RuleRef[];
  /** T11 part 2 adds the source checks. Without them nothing was checked at delivery. */
  verification?: CitedSource[];
};
