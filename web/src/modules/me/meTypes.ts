import type { operations, Schemas } from '@datropix/api-client';

/**
 * Employee self-service (`/v1/me/*`, T-0126): aliases of the generated contract types.
 * A `MySummary` section is `null` when the caller may not read his own data in that module
 * (the card is then not shown); no employee link → `employee_id` null and every section null.
 */

export type BalanceList = Schemas['BalanceList'];
export type Letter = Schemas['Letter'];
/** The employee view (T-0131): no investigation notes or other HR-internal fields. */
export type MyViolation = Schemas['MyViolation'];
export type MyViolationPage = Schemas['MyViolationPage'];
export type ViolationStatus = Schemas['ViolationStatus'];
export type SalaryAnswerInput = Schemas['SalaryAnswerInput'];
export type MyPayslipItem = Schemas['MyPayslipItem'];
export type MyPayslipPage = Schemas['MyPayslipPage'];
export type AttendanceToday = Schemas['AttendanceToday'];
export type MySummary = Schemas['MySummary'];

/** The payslip PDF language (`AR` | `EN`, same codes as the letters). */
export type PdfLanguage = NonNullable<NonNullable<operations['downloadMyPayslipPdf']['parameters']['query']>['language']>;
