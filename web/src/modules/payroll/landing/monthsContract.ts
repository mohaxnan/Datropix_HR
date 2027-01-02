import type { Schemas } from '@datropix/api-client';

// The shapes of the months page and of the log of a run as the server of #1133 writes them, by hand until the generated client has
// them: then these become `Schemas[...]`.

type Ref = Schemas['EmployeeRef'];

export type ActivityAction =
  | 'CREATED'
  | 'CALCULATED'
  | 'OUT_OF_DATE'
  | 'SENT'
  | 'APPROVED'
  | 'REJECTED'
  | 'RETURNED'
  | 'SEND_CANCELLED'
  | 'LOCKED'
  | 'REOPENED'
  | 'SKIPPED'
  | 'UNSKIPPED'
  | 'BANK_FILE'
  | 'SUMMARY_FILE';

export interface ActivityItem {
  at: string;
  action: ActivityAction;
  actor_kind: Schemas['ActorKind'];
  /** By his employee record today; null when the user has none. */
  by: Ref | null;
  /** The step of the approval, from 1. */
  step: number | null;
  people_count: number | null;
  net_total: number | null;
  reason_code: string | null;
  reason: string | null;
  /** Something was written, and this reader may not read it. */
  reason_withheld: boolean;
}
export interface RunActivityLog {
  run_id: string;
  items: ActivityItem[];
}

export interface AddedPerson {
  employee: Ref;
  hire_date: string;
  /** Null when no other group paid him before; its fields are null for a reader who may not see that group. */
  moved_from_group: Schemas['PayslipMovedFrom'] | null;
}
export interface RunAddedPeople {
  run_id: string;
  /** The last calculation, or the opening of a run that was never calculated. */
  since: string;
  items: AddedPerson[];
}

export interface EmployeeMonth {
  month: string;
  pay_group_id: string;
  legal_entity_id: string;
  name_ar: string;
  name_en: string | null;
  is_default: boolean;
  run_id: string | null;
  run_status: Schemas['RunStatus'] | null;
  is_trial: boolean;
  has_payslip: boolean;
}
export interface EmployeeMonths {
  employee: Ref;
  items: EmployeeMonth[];
}

/** How many calculated salaries of a run are in order. */
export interface MonthHealth {
  people_count: number;
  stopped_count: number;
  calculated_at: string;
}
/** What #1133 adds to a group of the month overview. */
export interface OverviewOfGroup {
  steps?: Schemas['PayrollMonthStep'][];
  /** `YYYY-MM`, the oldest first. */
  unrun_months?: string[];
  health?: MonthHealth | null;
}
