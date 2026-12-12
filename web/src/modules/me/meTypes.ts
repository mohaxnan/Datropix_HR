import type { Schemas } from '@datropix/api-client';

/**
 * Employee self-service (`/v1/me/*`, T-0126). DRAFT types: the shapes agreed with the backend
 * session (backend-T-0126-ess, 2026-12-12) before its contract block lands in `contracts/openapi.yaml`.
 * When it does, each type here becomes a `Schemas['…']` alias and `meApi` drops its cast.
 */

type PageInfo = Schemas['PageInfo'];
export type BalanceList = Schemas['BalanceList'];
export type Letter = Schemas['Letter'];
export type Violation = Schemas['Violation'];
export type ViolationPage = Schemas['ViolationPage'];
export type ViolationStatus = Schemas['ViolationStatus'];

/** One payslip of a LOCKED run (never drafts), newest month first. Amounts in halalas. */
export interface MyPayslipItem {
  payslip_id: string;
  run_id: string;
  /** `YYYY-MM`. */
  month: string;
  period_start: string;
  period_end: string;
  gross_amount: number;
  deduction_amount: number;
  net_amount: number;
  locked_at: string;
}

export interface MyPayslipPage {
  items: MyPayslipItem[];
  page: PageInfo;
}

/** Today's punches (attendance itself is computed up to yesterday, so no day status here). */
export interface AttendanceToday {
  date: string;
  punch_count: number;
  first_in: string | null;
  last_out: string | null;
}

/**
 * The home page in one call. A section is `null` when the caller may not read his own data in that
 * module (e.g. a manager-only role): the card is then not shown. No employee link → `employee_id`
 * null and every section null.
 */
export interface MySummary {
  employee_id: string | null;
  employee_code: string | null;
  full_name_ar: string | null;
  full_name_en: string | null;
  /** Civil date (Asia/Riyadh) the summary is for. */
  as_of: string;
  leave_balances: BalanceList | null;
  attendance_today: AttendanceToday | null;
  pending_requests: number | null;
  custody_open: number | null;
  custody_unacknowledged: number | null;
  open_violations: number | null;
  latest_payslip: MyPayslipItem | null;
  recent_letters: Letter[] | null;
}

/** Same codes as the letters `Language` enum (contract enums are UPPER_SNAKE). */
export type PdfLanguage = 'AR' | 'EN';
