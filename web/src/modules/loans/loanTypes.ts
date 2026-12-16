import type { Schemas } from '@datropix/api-client';

/** `/v1/loans/*` shapes of the contract (T-0154 B1). Money is integer halalas; months are `YYYY-MM`. */
export type Loan = Schemas['Loan'];
export type LoanInput = Schemas['LoanInput'];
export type LoanInstallment = Schemas['LoanInstallment'];
export type LoanKind = Schemas['LoanKind'];
export type LoanStage = Schemas['LoanStage'];
export type LoanSummary = Schemas['LoanSummary'];
export type InstallmentState = Schemas['InstallmentState'];
export type PayoutMethod = Schemas['PayoutMethod'];
export type DisburseInput = Schemas['DisburseInput'];
export type CorrectDisbursementInput = Schemas['CorrectDisbursementInput'];
export type LoanPayoutEntry = Schemas['LoanPayoutEntry'];
export type EarlySettlement = Schemas['EarlySettlement'];
export type CancelLoanInput = Schemas['CancelLoanInput'];
export type PostponeInput = Schemas['PostponeInput'];
export type PlanInput = Schemas['ReschedulePlanInput'];
export type RescheduleInput = Schemas['RescheduleInput'];
export type ReschedulePreview = Schemas['ReschedulePreview'];
export type EligibilityCheck = Schemas['EligibilityCheck'];
export type SettleInput = Schemas['SettleInput'];
export type SettleEffect = Schemas['SettleEffect'];
export type LoanChangeKind = Schemas['LoanChangeKind'];
export type LoanChangeStatus = Schemas['LoanChangeStatus'];
export type LoanChangeInput = Schemas['LoanChangeInput'];
export type LoanChangeRequest = Schemas['LoanChangeRequest'];
export type LoanChangeRequestList = Schemas['LoanChangeRequestList'];
export type LoanTimelineEntry = Schemas['LoanTimelineEntry'];
