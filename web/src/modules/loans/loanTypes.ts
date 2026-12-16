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
export type EarlySettlement = Schemas['EarlySettlement'];
