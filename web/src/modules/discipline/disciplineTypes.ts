import type { Schemas } from '@datropix/api-client';

/** Discipline shapes — the T-0124 contract (`contracts/openapi.yaml`, generated client). Money = integer halalas. */
export type ViolationType = Schemas['ViolationType'];
export type ViolationTypeInput = Schemas['ViolationTypeInput'];
export type ViolationTypeUpdate = Schemas['ViolationTypeUpdate'];
export type Violation = Schemas['Violation'];
export type ViolationInput = Schemas['ViolationInput'];
export type ViolationPage = Schemas['ViolationPage'];
export type ViolationStatus = Schemas['ViolationStatus'];
export type DeductionStatus = Schemas['DeductionStatus'];
export type Penalty = Schemas['Penalty'];
export type PenaltyKind = Schemas['PenaltyKind'];
export type PenaltyProposal = Schemas['PenaltyProposal'];
export type PenaltyPreviewInput = Schemas['PenaltyPreviewInput'];

export const PENALTY_KINDS: readonly PenaltyKind[] = [
  'WRITTEN_WARNING',
  'DEDUCTION',
  'SUSPENSION',
  'DISMISSAL_WITH_AWARD',
  'DISMISSAL_WITHOUT_AWARD',
  'WITHHOLD_RAISE',
  'DEFER_PROMOTION',
];

/** Warning codes the server attaches to a proposal / a violation. */
export const KNOWN_WARNINGS = ['NO_CONTRACT', 'DISCOVERED_OVER_30_DAYS_AGO', 'DISMISSAL_NEEDS_EOS', 'TABLE_NEEDS_VERIFICATION'] as const;
