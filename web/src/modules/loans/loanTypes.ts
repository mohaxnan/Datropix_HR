import type { Schemas } from '@datropix/api-client';

/** `/v1/loans/*` shapes of the contract (T-0154 B1). Money is integer halalas; months are `YYYY-MM`. */
export type Loan = Schemas['Loan'];
export type LoanConsentCheck = Schemas['LoanConsentCheck'];
export type LoanConsentQuestion = Schemas['LoanConsentQuestion'];
export type LoanConsentFigures = Schemas['LoanConsentFigures'];
export type LoanConsentAnswer = Schemas['LoanConsentAnswer'];
export type LoanConsentAnswerKind = Schemas['LoanConsentAnswerKind'];
export type LoanConsentInput = Schemas['LoanConsentInput'];
export type LoanMissingConsent = Schemas['LoanMissingConsent'];
export type LoanPreview = Schemas['LoanPreview'];
export type LoanInput = Schemas['LoanInput'];
export type LoanSkippedMonth = Schemas['LoanSkippedMonth'];
export type LoanMonthChange = Schemas['LoanMonthChange'];
export type SkipLoanMonthInput = Schemas['SkipLoanMonthInput'];
export type UndoLoanSkipInput = Schemas['UndoLoanSkipInput'];
export type ChangeLoanMonthAmountInput = Schemas['ChangeLoanMonthAmountInput'];
export type LoanInstallment = Schemas['LoanInstallment'];
export type LoanKind = Schemas['LoanKind'];
/** The company's types (T-0279 S4). */
export type LoanType = Schemas['LoanType'];
export type LoanTypeRef = Schemas['LoanTypeRef'];
export type LoanTypeList = Schemas['LoanTypeList'];
export type LoanTypeInput = Schemas['LoanTypeInput'];
export type LoanTypePatch = Schemas['LoanTypePatch'];
/** What one legal entity has of its own (T-0280 S4c). */
export type LoanPolicyEntity = Schemas['LoanPolicyEntity'];
export type LoanPolicyEntityList = Schemas['LoanPolicyEntityList'];
export type LoanScopePolicy = Schemas['LoanScopePolicy'];
export type LoanEntityPolicyInput = Schemas['LoanEntityPolicyInput'];
export type LoanTypeEntityInput = Schemas['LoanTypeEntityInput'];
export type LoanPayoutWay = Schemas['LoanPayoutWay'];
export type LoanPayoutWayInput = Schemas['LoanPayoutWayInput'];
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
export type ForgiveInput = Schemas['ForgiveInput'];
/** What was forgiven, and the loan after it (T-0279 S4). */
export type LoanForgiving = Schemas['LoanForgiving'];
export type SettleEffect = Schemas['SettleEffect'];
export type LoanChangeKind = Schemas['LoanChangeKind'];
export type LoanChangeStatus = Schemas['LoanChangeStatus'];
export type LoanChangeInput = Schemas['LoanChangeInput'];
export type LoanChangeRequest = Schemas['LoanChangeRequest'];
export type LoanChangeRequestList = Schemas['LoanChangeRequestList'];
export type LoanAddition = Schemas['LoanAddition'];
export type LoanAdditionInput = Schemas['LoanAdditionInput'];
/** One early payment as it was recorded (T-0279 S3). */
export type LoanSettlement = Schemas['LoanSettlement'];
export type LoanTimelineEntry = Schemas['LoanTimelineEntry'];
/** What the sender of a request may say about its payout. */
export type LoanPayoutChoice = Schemas['LoanPayoutChoice'];
