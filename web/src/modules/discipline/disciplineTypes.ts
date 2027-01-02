import type { Schemas } from '@datropix/api-client';

/** Discipline shapes — the T-0124 contract (`contracts/openapi.yaml`, generated client). Money = integer halalas. */
export type ViolationType = Schemas['ViolationType'];
export type ViolationCategory = Schemas['ViolationCategory'];
export type ViolationCategoryInput = Schemas['ViolationCategoryInput'];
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
/** T-0142: the employee's side of a case — statement, objection (Art. 72), timeline. */
export type MyViolation = Schemas['MyViolation'];
export type Objection = Schemas['Objection'];
export type ObjectionPage = Schemas['ObjectionPage'];
export type ObjectionStatus = Schemas['ObjectionStatus'];
export type ObjectionOutcome = Schemas['ObjectionOutcome'];
export type ObjectionDecisionInput = Schemas['ObjectionDecisionInput'];
export type ViolationTimeline = Schemas['ViolationTimeline'];
export type ViolationEvent = Schemas['ViolationEvent'];
export type ViolationEventKind = Schemas['ViolationEventKind'];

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
export const KNOWN_WARNINGS = ['NO_CONTRACT', 'DISCOVERED_OVER_30_DAYS_AGO', 'DISMISSAL_NEEDS_EOS', 'TABLE_NEEDS_VERIFICATION', 'PENALTY_BASE_NOT_WORKED_OUT'] as const;

/** T-0299: the log, exemptions, reports and the sources of a rule. */
/** The code of a severity of the company (T-0327): its words stand in `ViolationSeverityLevel`. */
export type ViolationSeverity = Schemas['ViolationSeverity'];
export type ViolationSeverityLevel = Schemas['ViolationSeverityLevel'];
export type ViolationTelling = Schemas['ViolationTelling'];
export type ViolationCategoryCount = Schemas['ViolationCategoryCount'];
export type ViolationLogState = Schemas['ViolationLogState'];
export type ViolationLogEntry = Schemas['ViolationLogEntry'];
export type ViolationLogPage = Schemas['ViolationLogPage'];
export type ViolationLogDetail = Schemas['ViolationLogDetail'];
export type ViolationExemption = Schemas['ViolationExemption'];
export type ViolationExemptionInput = Schemas['ViolationExemptionInput'];
export type TakenMoney = Schemas['TakenMoney'];
export type ViolationReport = Schemas['ViolationReport'];
export type ViolationReportStatus = Schemas['ViolationReportStatus'];
export type ViolationReportInput = Schemas['ViolationReportInput'];
export type ViolationReportUpdate = Schemas['ViolationReportUpdate'];

/** The files of a violation, and of the report it came from, are kept under this kind of record. */
export const VIOLATION_FILES = 'discipline_violation';
