// SPDX-License-Identifier: Apache-2.0
// The types of the evidence reads. The contract has one Rust owner, airk-core, and
// packages/contracts-gen/evidence.ts is generated from it. This file re-exports the
// generated types and states what a view leaves out of a request.
import type {
  EvidenceOperation as ServedOperation, EvidenceReadReply as ServedReply, EvidenceReadRequest as ServedRequest, EvidenceResult as ServedResult,
  LocationTreeInput, LocationTreeRequest as ServedTreeRequest, ReadInput as ServedReadInput, ReadOutput as ServedReadOutput,
} from '../../../contracts-gen/evidence';

export type {
  ChangeMapReply, ChangeMapRequest, ChangeRole, ChangeSubject, CitedSource, Claim, ClaimBasis, ClaimGap, ContentStaleness, CoverageGap, DocumentExcerpt, DocumentLocation, DocumentReply, EvidenceBase, EvidenceCitation,
  FailureCode, FolderFreshness, FolderRefresh, FreshnessReason, HitKind, IndexFreshness, LineLimit, Location, LocationInclude, LocationMode,
  LocationRequest, LocationRow, LocationSelector, LocationTreeReply, MatchMode, MissingEvidence, MissingKind, ProfileFocus, ProfileReply, ProfileRequest, Property,
  ReadContext, ReadStatus, Relation, RelationTarget, Relationship, RelationshipFocus, ResolvingCheck, ResultCategory, ResultFilters, ResultOrder, ResultTotal, RuleRef, SearchInput,
  SearchOutput, SearchResult, SourceCheckState, Statement, Subject, SubjectKind, Support, UnavailableKind,
} from '../../../contracts-gen/evidence';

/** A view reads passages. It asks for no outline, and it opens and checks no reference. */
export type ReadOutput = Exclude<ServedReadOutput, { kind: 'outline' }>;
export type CodeRead = Extract<ReadOutput, { kind: 'code' }>;
/** A view names only the detail it wants. The service reads an absent member as its default. */
export type ReadInput = { path: string } & Partial<Omit<ServedReadInput, 'path' | 'ref' | 'outline'>>;

/** What a view leaves out. The host adds the first two, and without `limits` the service takes its own. */
type HostMembers = 'usage_client' | 'read_attempt' | 'limits';
export type EvidenceReadRequest = Omit<ServedRequest, HostMembers | 'operation'> & { operation: EvidenceOperation };
export type LocationTreeRequest = Omit<ServedTreeRequest, HostMembers | 'input'> & {
  input: Omit<LocationTreeInput, 'parent'> & Partial<Pick<LocationTreeInput, 'parent'>>;
};

export type EvidenceOperation =
  | Exclude<ServedOperation, { op: 'read' | 'verify' }>
  | { op: 'read'; input: ReadInput };
export type EvidenceResult =
  | Exclude<ServedResult, { op: 'read' | 'verify' }>
  | { op: 'read'; output: ReadOutput };
export type EvidenceReadReply = Omit<ServedReply, 'result'> & { result: EvidenceResult };
