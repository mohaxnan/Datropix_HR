/**
 * `/v1/loans/*` shapes (loans and salary advances — T-0122). Mirrors the backend structs of
 * `backend/crates/loans/src/loans.rs` in the T-0122 backend worktree (not pushed when the screens
 * were built — card T-0122w decision L1). They become `Schemas['…']` once `contracts/openapi.yaml`
 * carries the loans block. Money is integer halalas; months are `YYYY-MM`.
 */

export type LoanKind = 'LOAN' | 'ADVANCE';
export type LoanStatus = 'PENDING' | 'ACTIVE' | 'COMPLETED' | 'REJECTED' | 'CANCELLED';
export type CompletedVia = 'PAYROLL' | 'EARLY_SETTLEMENT' | 'EOS';
export type InstallmentStatus = 'SCHEDULED' | 'DEDUCTED' | 'SETTLED' | 'CANCELLED';

export interface LoanInstallment {
  seq: number;
  /** `YYYY-MM`: the payroll month it is deducted in. */
  due_month: string;
  amount: number;
  status: InstallmentStatus;
  /** The payroll run that holds (calculated) or deducted it. */
  payroll_run_id: string | null;
  closed_at: string | null;
}

export interface Loan {
  id: string;
  employee_id: string;
  kind: LoanKind;
  principal: number;
  installment_count: number;
  first_month: string;
  status: LoanStatus;
  completed_via: CompletedVia | null;
  approval_request_id: string | null;
  repaid: number;
  /** Still to be repaid (ACTIVE loans only; 0 otherwise). */
  outstanding: number;
  note: string | null;
  installments: LoanInstallment[];
  decided_at: string | null;
  completed_at: string | null;
  created_at: string;
}

export interface LoanPage {
  items: Loan[];
  page: { has_more: boolean; next_cursor?: string | null };
}

export interface LoanInput {
  /** Omitted = the signed-in employee's own request. */
  employee_id?: string;
  kind: LoanKind;
  principal: number;
  installment_count: number;
  first_month: string;
  note?: string | null;
}

export interface EarlySettlement {
  /** Settled now (paid by the employee outside payroll). */
  settled_amount: number;
  /** Installments a calculated payroll run already holds: that run deducts them. */
  left_in_payroll: number;
  loan: Loan;
}
