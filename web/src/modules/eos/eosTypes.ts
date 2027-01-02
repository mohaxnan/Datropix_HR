import type { Schemas } from '@datropix/api-client';

/**
 * `/v1/eos/*` shapes (end of service — T-0122, custody resolution T-0125): the generated contract
 * types (`contracts/openapi.yaml`), nothing re-declared here. Money is integer halalas; civil dates
 * `YYYY-MM-DD`.
 */

export type TerminationType = Schemas['TerminationType'];

/** Every termination type, in the order the form lists them. */
export const TERMINATION_TYPES = [
  'EMPLOYER_TERMINATION',
  'CONTRACT_END',
  'RESIGNATION',
  'ART_81_EMPLOYEE_EXIT',
  'FORCE_MAJEURE',
  'RETIREMENT',
  'DEATH',
  'ART_80_DISMISSAL',
] as const satisfies readonly TerminationType[];

/** Every value the server accepts: the calculator's list plus the types an exit case gives (T-0152). */
export const ALL_TERMINATION_TYPES: readonly TerminationType[] = [
  ...TERMINATION_TYPES,
  'RESIGNATION_ART_87',
  'ART_77_UNLAWFUL',
  'PROBATION',
  'MUTUAL_AGREEMENT',
  'CLOSURE',
];

export type SettlementStatus = Schemas['SettlementStatus'];
export type ServicePeriod = Schemas['ServicePeriod'];
export type EosLine = Schemas['EosLine'];
export type Settlement = Schemas['Settlement'];
export type SettlementPage = Schemas['SettlementPage'];
export type SettlementInput = Schemas['SettlementInput'];
export type RecalculateInput = Schemas['RecalculateInput'];
export type SettlementDocument = Schemas['SettlementDocument'];
/** One un-returned custody item on the settlement and the charge HR entered (null = not charged). */
export type CustodyItem = Schemas['CustodyItem'];
export type CustodyCharge = Schemas['CustodyCharge'];
export type SettlementCustodyInput = Schemas['SettlementCustodyInput'];
/** What a settlement read of its exit case, and what HR says about its exit lines (T-0152 S2). */
export type SettlementExit = Schemas['SettlementExit'];
export type SettlementExitLinesInput = Schemas['SettlementExitLinesInput'];
/** One part of the monthly wage of a settlement (T-0280 S4a). */
export type SettlementWagePart = Schemas['SettlementWagePart'];
/** The payment HR recorded, the wrong records that were taken back, and what is sent for each (T-0290 W4). */
export type SettlementPayment = Schemas['SettlementPayment'];
export type SettlementPaymentReversal = Schemas['SettlementPaymentReversal'];
export type SettlementPaymentInput = Schemas['SettlementPaymentInput'];
export type SettlementPaymentReversalInput = Schemas['SettlementPaymentReversalInput'];
/** What HR adds to a draft by hand, and the amounts it sets instead of the calculated ones (T-0290 S-G). */
export type SettlementEntry = Schemas['SettlementEntry'];
export type SettlementEntryInput = Schemas['SettlementEntryInput'];
export type SettlementRequestInput = Schemas['SettlementRequestInput'];
export type SettlementEntryUpdate = Schemas['SettlementEntryUpdate'];
export type SettlementRemark = Schemas['SettlementRemark'];
export type OwedEarlierMonth = Schemas['OwedEarlierMonth'];
export type AnsweredEarlierMonth = Schemas['AnsweredEarlierMonth'];
export type EarlierMonthAnswerInput = Schemas['EarlierMonthAnswerInput'];
export type SettlementRemarkInput = Schemas['SettlementRemarkInput'];
export type SettlementRemarkUpdate = Schemas['SettlementRemarkUpdate'];
export type SettlementEdit = Schemas['SettlementEdit'];
export type SettlementAmountInput = Schemas['SettlementAmountInput'];
export type SettlementAmountChange = Schemas['SettlementAmountChange'];
export type EntryKind = 'ADDITION' | 'DEDUCTION';
