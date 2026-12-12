/**
 * `/v1/eos/*` shapes (end of service — T-0122). Mirrors the backend structs of
 * `backend/crates/eos/src/{settlements,rules}.rs` in the T-0122 backend worktree (not pushed when the
 * screens were built — card T-0122w decision E1). They become `Schemas['…']` once
 * `contracts/openapi.yaml` carries the EOS block. Money is integer halalas; civil dates `YYYY-MM-DD`.
 */

/** Why the employment ends (backend `TerminationType`). */
export const TERMINATION_TYPES = [
  'EMPLOYER_TERMINATION',
  'CONTRACT_END',
  'RESIGNATION',
  'ART_81_EMPLOYEE_EXIT',
  'FORCE_MAJEURE',
  'RETIREMENT',
  'DEATH',
  'ART_80_DISMISSAL',
] as const;
export type TerminationType = (typeof TERMINATION_TYPES)[number];

export type SettlementStatus = 'DRAFT' | 'PENDING_APPROVAL' | 'CONFIRMED' | 'CANCELLED';

/** Completed service, calendar years / months / days (hire date … last working day). */
export interface ServicePeriod {
  years: number;
  months: number;
  days: number;
}

/** One self-describing line: EOS_FIRST_PERIOD, EOS_LATER_PERIOD, RESIGNATION_REDUCTION, NO_AWARD, LEAVE_ENCASHMENT, LOAN_OUTSTANDING. */
export interface EosLine {
  code: string;
  kind: 'EARNING' | 'DEDUCTION';
  /** Halalas, ≥ 0 (the kind gives the direction). */
  amount: number;
  quantity: number | null;
  unit: 'DAYS' | 'DAYS_X100' | null;
  /** "5000bp" or a fraction "1/3". */
  rate: string | null;
}

export interface Settlement {
  id: string;
  employee_id: string;
  termination_type: TerminationType;
  last_working_day: string;
  status: SettlementStatus;
  /** Hire date … last working day, inclusive. */
  service_days: number;
  service: ServicePeriod;
  /** Monthly wage the award is based on (default basic + housing). */
  wage_base: number;
  full_award: number;
  /** "1/1", "2/3", "0/1"… */
  award_fraction: string;
  award_amount: number;
  leave_days_x100: number;
  leave_encashment: number;
  loan_deduction: number;
  /** Installments a calculated payroll run already holds (deducted by that run, not here). */
  loans_in_payroll: number;
  /** award + leave − loans; NEGATIVE when the employee owes the rest. */
  net_amount: number;
  lines: EosLine[];
  rules_effective_from: string;
  /** NO_CONTRACT, NET_NEGATIVE, LOANS_IN_PAYROLL, RULES_NEED_VERIFICATION, NO_ANNUAL_LEAVE_TYPE. */
  warnings: string[];
  approval_request_id: string | null;
  note: string | null;
  calculated_at: string;
  submitted_at: string | null;
  confirmed_at: string | null;
  created_at: string;
}

export interface SettlementPage {
  items: Settlement[];
  page: { has_more: boolean; next_cursor?: string | null };
}

export interface SettlementInput {
  employee_id: string;
  termination_type: TerminationType;
  last_working_day: string;
  note?: string | null;
}

export interface RecalculateInput {
  termination_type?: TerminationType;
  last_working_day?: string;
}

/** Everything the printable settlement needs (GET …/document). */
export interface SettlementDocument {
  settlement: Settlement;
  employee: { employee_code: string; full_name_ar: string; full_name_en: string; hire_date: string };
  legal_entity: { name_ar: string; name_en: string };
  /** True until CONFIRMED: printed as a draft. */
  is_draft: boolean;
  generated_on: string;
}
