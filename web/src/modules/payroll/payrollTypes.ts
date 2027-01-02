import type { Schemas } from '@datropix/api-client';

/**
 * Payroll shapes — DRAFT of the T-0121 contract (`/v1/payroll/*`), mirrored from the backend crate
 * `payroll` (runs.rs, components.rs, payslips.rs, calc.rs, gosi.rs) while `contracts/openapi.yaml`
 * does not carry the payroll block yet. Once it does, every type here becomes `Schemas['…']`
 * (card T-0121w decision W1). Money is ALWAYS an integer number of halalas (1 SAR = 100).
 */

/** SKIPPED: the month gets no salary run (T-0244 S5); not a step of the run, so not in RUN_STATUSES. */
export type RunStatus = 'DRAFT' | 'CALCULATED' | 'REVIEWED' | 'APPROVED' | 'LOCKED' | 'SKIPPED';
export const RUN_STATUSES: readonly RunStatus[] = ['DRAFT', 'CALCULATED', 'REVIEWED', 'APPROVED', 'LOCKED'];

/** A locked payslip that took too much for a sick leave (T-0228). */
export type UnderpaidSickLeave = Schemas['UnderpaidSickLeave'];

export interface PageInfo {
  has_more: boolean;
  next_cursor?: string | null;
}

export interface PayrollRun {
  id: string;
  legal_entity_id: string;
  /** `YYYY-MM`. */
  month: string;
  period_start: string;
  period_end: string;
  /** The days whose attendance and unpaid leave it counts: its month, or from one cut-off day to the next (T-0288). Absent from a server of the release before. */
  attendance_window?: Schemas['AttendanceWindow'];
  status: RunStatus;
  approval_request_id: string | null;
  employee_count: number;
  gross_total: number;
  deduction_total: number;
  net_total: number;
  employer_contribution_total: number;
  warning_count: number;
  calculated_at: string | null;
  reviewed_at: string | null;
  approved_at: string | null;
  locked_at: string | null;
  created_at: string;
  /** Entries changed after the last calculation: recalculate before sending for approval (T-0168). */
  needs_recalculation: boolean;
  /**
   * Of a run that needs it: NEEDED = it is not sent before it is calculated again; POSSIBLE = something was decided after the
   * calculation that may move the pay, which the server finds out when the run is sent (T-0290). Not sent by an older server.
   */
  recalculation?: 'NEEDED' | 'POSSIBLE' | null;
  /** Who was paid and who is still due; only of a LOCKED run (T-0150). */
  payment?: Schemas['RunPaymentSummary'] | null;
  /** How often it was reopened after its lock; sent back as `expected_reopen_count` (T-0244 S2). Optional in the generated client. */
  reopen_count?: number;
  /** The last reopening after a lock; null = never reopened. */
  reopened_at?: string | null;
  /** The last export of its bank (WPS) file; null = none. */
  wps_exported_at?: string | null;
  /** A trial run (T-0244 S9): calculated and exported, never sent, locked, skipped or paid. Optional in the generated client. */
  is_trial?: boolean;
  /** Why the month was skipped; null unless SKIPPED (T-0244 S5). Optional in the generated client. */
  skip_reason?: string | null;
  /** When the month was skipped; null unless SKIPPED. */
  skipped_at?: string | null;
  /** `YYYY-MM` of the month right before this one when it was skipped: its wage is not added to this run (T-0244 S5). */
  previous_month_skipped?: string | null;
  /** The pay group the run pays (T-0250 S1): the default group of its legal entity unless it was made for another. Optional in the generated client. */
  pay_group_id?: string;
  /** The names of that group. */
  pay_group?: Schemas['RunPayGroup'] | null;
  /** Calculated, and every person is left out or it has nobody: no payment step; sent and locked like any run (T-0250 S1). */
  nobody_to_pay?: boolean;
  /** What the wage of a day is divided by and how a part month is paid in this run: taken from the calculation settings when it was opened, and kept (T-0251 S1). Optional in the generated client. */
  day_rules?: Schemas['DayRules'];
  /** The day the salaries are transferred, by the pay day of the group (T-0280 S1); null = the group has none. Shown, no amount follows it. */
  pay_date?: string | null;
  /** Written at the lock when the payslips are shared on a later day; null = shared from the lock on, or not locked. */
  payslips_shared_from?: string | null;
  /** The last file of entries that was saved into it (T-0280 S5); null = none. */
  last_entry_file?: Schemas['RunEntryFile'] | null;
}

/** What skipping a month gives back to waiting (T-0244 S5 safeguards): a preview for an open run, the stored list after. */
export type PayrollSkipItems = Schemas['PayrollSkipItems'];
export type PayrollSkipItem = Schemas['PayrollSkipItem'];
export type PayrollSkipItemKind = Schemas['PayrollSkipItemKind'];
export type PayrollSkipItemOutcome = Schemas['PayrollSkipItemOutcome'];

export interface PayrollRunPage {
  items: PayrollRun[];
  page: PageInfo;
}

export interface PayrollRunInput {
  legal_entity_id: string;
  month: string;
}

export type EntryKind = 'ADDITION' | 'DEDUCTION' | 'OVERTIME';
export const ENTRY_KINDS: readonly EntryKind[] = ['ADDITION', 'DEDUCTION', 'OVERTIME'];

export interface RunEntry {
  id: string;
  run_id: string;
  employee_id: string;
  kind: EntryKind;
  code: string;
  /** The free name as saved with this entry (T-0180); absent for a listed type and for overtime. */
  name_ar?: string | null;
  name_en?: string | null;
  /** Halalas; null for overtime (the calculation prices the minutes). */
  amount: number | null;
  overtime_minutes: number | null;
  /** ADDITION / DEDUCTION in work days instead of an amount (T-0198d): the calculation prices them. */
  days?: number | null;
  /** OUTSIDE_RUN: recorded here and paid by hand, in no amount of the payslip (T-0280 S3f). Missing = in the run. */
  payment_way?: EntryPaymentWay;
  /** Grows with every change (T-0198 item 3). An entry without it cannot be edited. */
  version?: number;
  note: string | null;
  /** PRIOR_OVERPAYMENT only: the date of the employee's written consent to this amount (T-0229). */
  consent_on?: string | null;
  /** Files that can be opened or are still being checked; one that failed the check is not counted (T-0111 F3). */
  file_count: number;
  /** Files nobody can open: harmful, or their check could not be done (T-0222). Not in `file_count`. */
  unusable_file_count?: number;
  /** What the system takes or pays by itself as well, by its code; on an addition: an approved trip or ticket request that is not paid yet. */
  also_taken_by_system?: string | null;
  created_at: string;
}

/** What to check for the lawfulness of a deduction; a hint that refuses nothing (T-0170). */
/** What deleting a run takes away and sets free (T-0226). */
export type PayrollRunDeletion = Schemas['PayrollRunDeletion'];
export type EntryLegalWarning = Schemas['EntryLegalWarning'];

export interface RunEntryList {
  items: RunEntry[];
  /** Only for an open run, at most one per entry. */
  legal_warnings?: EntryLegalWarning[];
}

export interface RunEntryInput {
  employee_id: string;
  kind: EntryKind;
  /** A listed type or a remembered name; not together with `name_ar`. */
  code?: string | null;
  /** A free name in any language: the company remembers it. */
  name_ar?: string | null;
  name_en?: string | null;
  amount?: number | null;
  overtime_minutes?: number | null;
  /** 1–31 work days instead of amount, code and name; the note is then required (T-0198d, PR #447). */
  days?: number | null;
  note?: string | null;
  /** An addition with an amount only; left out = the default of the item (of an edit: the way it has). */
  payment_way?: EntryPaymentWay;
  /** Only with PRIOR_OVERPAYMENT: the date on the paper he signed (T-0229). */
  consent_on?: string | null;
  /** One per opened form, sent again with every retry: the server stores the entry once (q406-1). */
  idempotency_key?: string | null;
  /** Why: 3 to 300 characters, for HR only (T-0278 S3). Every form of the page asks for it. */
  reason?: string | null;
}

/** A change of one entry: only what is sent changes; employee and kind stay (T-0198 item 3, PR #450). */
export interface RunEntryUpdate extends Omit<RunEntryInput, 'employee_id' | 'kind' | 'idempotency_key'> {
  /** The `version` the person saw; another one now: 409 STALE_VERSION. */
  expected_version: number;
}

/** Where a single entry was written, for its audit row only (`?source=`, T-0244 S3); bulk and Excel have their own. */
export type EntrySource = 'TABLE_CELL' | 'ENTRY_LIST';

/** The same entry for several employees: all or nothing, one key for the whole call (T-0198 item 2). */
export type RunEntriesInput = Schemas['RunEntriesInput'] & {
  /** As in `RunEntryInput` (PR #447). */
  days?: number | null;
};

/** A name an addition or a deduction can be saved with: a listed type or a remembered name. */
export type EntryName = Schemas['EntryName'];
export type EntryNameList = Schemas['EntryNameList'];
export type CompanyEntryName = Schemas['CompanyEntryName'];
export type CompanyEntryNamePatch = Schemas['CompanyEntryNamePatch'];
export type DeductionBasis = Schemas['DeductionBasis'];
export type EntryNameJoinPreview = Schemas['EntryNameJoinPreview'];
export type EntryNameJoinInput = Schemas['EntryNameJoinInput'];
export type EntryNamesJoined = Schemas['EntryNamesJoined'];
/** An allowance, an addition or a deduction as the company sets it up (T-0280 S2). */
export type PayItem = Schemas['PayItem'];
/** A ready item the company took off its list. */
export type RemovedPayItem = Schemas['RemovedPayItem'];
export type PayItemKind = Schemas['PayItemKind'];
export type PayItemList = Schemas['PayItemList'];
export type PayItemInput = Schemas['PayItemInput'];
export type PayItemPatch = Schemas['PayItemPatch'];
/** A deduction attendance or leave works out (T-0280 S3d). */
export type AttendanceItem = Schemas['AttendanceItem'];
export type AttendanceItemCheck = Schemas['AttendanceItemCheck'];
export type AttendanceItemSample = Schemas['AttendanceItemSample'];
export type AttendanceItemInput = Schemas['AttendanceItemInput'];
export type EntryPaymentWay = Schemas['EntryPaymentWay'];
export type PayItemSetting = Schemas['PayItemSetting'];
export type PayItemSettingInput = Schemas['PayItemSettingInput'];
export type FormulaCheck = Schemas['FormulaCheck'];
export type FormulaCheckInput = Schemas['FormulaCheckInput'];

/** The items of a run with their printed names, one per code and kind (T-0180). */
export type RunColumn = Schemas['RunColumn'];
export type RunColumns = Schemas['RunColumns'];
export type RunRowTotals = Schemas['RunRowTotals'];
/** A note of the payroll team on one person in one run (T-0280 S5). */
export type RunNote = Schemas['PayrollRunNote'];
export type RunEntryFile = Schemas['RunEntryFile'];
/** The sums of a run's or a payslip's groups, in halalas, as the server adds them (T-0235). */
export type RunGroupTotals = Schemas['RunGroupTotals'];
export type RunColumnGroup = Schemas['RunColumnGroup'];
/** The salary table to download: people and columns by name, never an amount (T-0201). */
export type RunTableInput = Schemas['RunTableInput'];
export type RunTableColumn = Schemas['RunTableColumn'];
export type TableColumnName = Schemas['RunTableColumnName'];

export type LineKind = 'EARNING' | 'DEDUCTION' | 'EMPLOYER';
export type LineUnit = 'DAYS' | 'MINUTES';

export interface PayLine {
  /** BASIC, HOUSING, OTHER, a recurring component code, OVERTIME, ABSENCE, UNPAID_LEAVE, SICK_LEAVE_REDUCED, MISSING_PUNCH, LATE, GOSI_EMPLOYEE, GOSI_EMPLOYER, or a one-off entry code. */
  code: string;
  kind: LineKind;
  /** The free name when the run was calculated (T-0180): it stays when the name changes later. */
  name_ar?: string | null;
  name_en?: string | null;
  /** With JOINER_DIFFERENCE_BASIC and JOINER_DIFFERENCE_ALLOWANCE: the component whose days before joining these are (T-0278 S7);
   * with PAID_LEAVE_BASIC and PAID_LEAVE_ALLOWANCE: the one whose days of annual leave these are (T-0280 S7). */
  of_code?: string | null;
  /** The rule and the values used, for an allowance that is worked out by a formula (T-0280 S3). */
  formula?: Schemas['LineFormula'] | null;
  /** Halalas, ≥ 0 (the kind gives the direction). */
  amount: number;
  quantity: number | null;
  /** Days in hundredths, in a month with half a day; `quantity` is rounded down then. */
  quantity_x100?: number | null;
  unit: LineUnit | null;
  /** Basis points: the GOSI rate; SICK_LEAVE_REDUCED: the share of the daily wage deducted. */
  rate_bp: number | null;
  /** OVERTIME only: how the hour was priced. Missing from a payslip calculated before T-0218. */
  overtime?: Schemas['OvertimeBasis'] | null;
  /** CORRECTION_ADDED and CORRECTION_DEDUCTED only: whose difference this is (T-0203). */
  correction?: Schemas['CorrectedPayslip'] | null;
  /** EARLIER_MONTH_PAY only: the month since joining that this line pays (T-0280 S7). */
  earlier_month?: Schemas['EarlierMonthPay'] | null;
  /** Pay of an earlier month that is basic salary or an allowance: the column of its code it is in (T-0278). Missing from a payslip calculated before. */
  column_part?: Schemas['RunColumnPart'] | null;
}

/** The correction of a locked payslip (T-0203). */
export type PayslipCorrection = Schemas['PayslipCorrection'];
export type PayslipCorrectionLine = Schemas['PayslipCorrectionLine'];
export type PayslipCorrectionDraft = Schemas['PayslipCorrectionDraft'];
export type PayslipCorrectionInput = Schemas['PayslipCorrectionInput'];
export type PayslipCorrectionPreview = Schemas['PayslipCorrectionPreview'];
export type PayslipCorrectionStart = Schemas['PayslipCorrectionStart'];
export type PayslipCorrectionCancelReason = Schemas['PayslipCorrectionCancelReason'];

export type GosiRegime = 'SAUDI_LEGACY' | 'SAUDI_NEW' | 'NON_SAUDI';

/** What a payslip was calculated from, incl. the amounts a legal cap carried to next month (T-0125). */
export type PayslipFacts = Schemas['PayslipFacts'];
/** A record behind an amount that the calculation took from another module (T-0278 S3). */
export type PayslipSource = Schemas['PayslipSource'];

/** Everything that happened to the amounts entered for one person of a run, and what an entry said at one time (T-0278 S3). */
export type PayrollEntryHistory = Schemas['PayrollEntryHistory'];
export type PayrollEntryRecord = Schemas['PayrollEntryRecord'];
export type PayrollEntryEvent = Schemas['PayrollEntryEvent'];
export type EntryValuesThen = Schemas['EntryValues'];

/** Where the attendance of a run or of one payslip came from, and what of it counted (T-0149 part 3). */
export type RunAttendance = Schemas['RunAttendance'];
export type PayslipAttendance = Schemas['PayslipAttendance'];
/** An amount due this month that Art. 70 / Art. 93 moved to a later month. */
export type CarriedLine = Schemas['CarriedLine'];
export type CarryReason = Schemas['CarryReason'];

/** Why days of the month are not paid, or not in full (T-0198d). */
export type UnpaidReason = 'JOINED' | 'LEFT' | 'NOT_EMPLOYED' | 'NO_CONTRACT' | 'ABSENCE' | 'MISSING_PUNCH' | 'UNPAID_LEAVE' | 'SICK_LEAVE';

export interface UnpaidDays {
  reason: UnpaidReason;
  days: number;
  /** The unpaid share of each day in basis points: 2500 = a sick day paid at 75 %. */
  unpaid_bp: number;
  /** Halalas; null = not known (a payslip from before). */
  amount: number | null;
}

/** `days_paid = days_in_month − days_not_paid + days_added − days_deducted`. */
export interface WorkDays {
  days_in_month: number;
  days_paid: number;
  days_not_paid: number;
  /** What one day divides the monthly wage by. */
  day_divisor: number;
  unpaid: UnpaidDays[];
  days_added: number;
  days_added_amount: number;
  days_deducted: number;
  days_deducted_amount: number;
}

export interface Payslip {
  id: string;
  run_id: string;
  employee_id: string;
  employee_code: string;
  gosi_regime: GosiRegime | null;
  days_in_period: number;
  employed_days: number;
  gross_amount: number;
  deduction_amount: number;
  net_amount: number;
  employer_contribution: number;
  /** What the shares are counted on, and both of them (T-0278 S10); left out without social insurance. */
  social_insurance?: Schemas['PayslipSocialInsurance'] | null;
  /** What a court-order hold kept back (its SALARY_HELD lines); left out when no hold kept anything (T-0244, u811-17). */
  held_amount?: number | null;
  lines: PayLine[];
  facts: PayslipFacts;
  /** Missing from a server before T-0198d (PR #447). */
  work_days?: WorkDays;
  warnings: string[];
  /** Only when one payslip of a followed LOCKED run is read (T-0150). */
  payment?: Schemas['PayslipPayment'] | null;
  /** The company's names of this employee's own pay components; empty in the list of a run (T-0168). */
  component_names: Schemas['PayComponentName'][];
}

/** One employee's payroll months of a year, with the total of the LOCKED ones (T-0168). */
export type PayHistory = Schemas['PayHistory'];
export type PayHistoryMonth = Schemas['PayHistoryMonth'];

/** A person of the run's table as recorded today (T-0198 item 5, PR #442). His numbers only masked, and only when asked for (T-0278 S11). */
export type PayslipEmployee = Schemas['PayslipEmployee'];

export type RunEstablishment = Schemas['RunEstablishment'];

export interface PayslipPage {
  items: Payslip[];
  /** The people of `items`; missing from a server before #442. */
  employees?: PayslipEmployee[];
  /** Where the people of the run are registered for social insurance (T-0278 S11). */
  establishment?: RunEstablishment;
  page: PageInfo;
}

export type ComparisonChange = 'NEW' | 'REMOVED' | 'CHANGED' | 'SAME';

export interface ComparisonItem {
  employee_id: string;
  employee_code: string;
  change: ComparisonChange;
  previous_net: number | null;
  current_net: number | null;
  net_difference: number;
  previous_gross: number | null;
  current_gross: number | null;
  changed_codes: string[];
}

export interface RunComparison {
  run_id: string;
  previous_run_id: string | null;
  previous_month: string;
  previous_net_total: number;
  current_net_total: number;
  net_difference: number;
  items: ComparisonItem[];
  /** The printed name of every code in `changed_codes`. */
  names?: Schemas['PayComponentName'][];
}

export interface ContractComponents {
  contract_id: string;
  basic_salary: number;
  housing_allowance: number;
  other_allowances: number;
  weekly_hours: number;
}

export interface PayComponent {
  id: string;
  employee_id: string;
  code: string;
  name_ar: string;
  name_en: string;
  amount: number;
  effective_from: string;
  effective_to: string | null;
  created_at: string;
}

export interface EmployeePay {
  employee_id: string;
  contract: ContractComponents | null;
  components: PayComponent[];
  monthly_total: number;
}

export type PayComponentInput = Schemas['PayComponentInput'];

/** Why someone is left out of the bank file (contract `SkipReason`, T-0150, T-0244 S8). */
export type WpsSkipReason = Schemas['SkipReason'];
export type WpsSkipped = Schemas['WpsSkipped'];

/** The bank file (WPS) of a locked run: returned to the caller, never sent anywhere by the server (personal data). */
export type WpsFile = Schemas['WpsFile'];
export type WpsFileInput = Schemas['WpsFileInput'];
export type WpsHeaderGap = Schemas['WpsHeaderGap'];

/** Who stops a calculated run from being sent, and why (T-0229). */
export type SendingStop = Schemas['PayrollSendingStop'];
export type StopEntry = Schemas['PayrollStopEntry'];
/** An attendance difference against an employee that the run does not take yet. */
export type WaitingDifference = Schemas['RunWaitingDifference'];
/** Above half with a court decision, in every status of the run. */
export type AllowedByCourt = Schemas['PayrollAllowedByCourt'];
export type CourtDecision = Schemas['CourtDecision'];
export type CourtDecisionInput = Schemas['CourtDecisionInput'];

/** The approvals request type every run goes through (backend `payroll::APPROVAL_TYPE_CODE`). */
export const RUN_APPROVAL_TYPE_CODE = 'payroll_run';

/** The annual ticket policy of the company (T-0282). */
export type TicketPolicy = Schemas['TicketPolicy'];
export type TicketPolicyInput = Schemas['TicketPolicyInput'];
export type TicketCostInput = Schemas['TicketCostInput'];
export type TicketPayment = Schemas['TicketPayment'];

/** The hour rate policies of the company (T-0285). */
export type HourPolicy = Schemas['HourPolicy'];
export type HourPolicyInput = Schemas['HourPolicyInput'];
export type HourPolicyUpdate = Schemas['HourPolicyUpdate'];
export type HourPolicySaved = Schemas['HourPolicySaved'];
export type HourPolicyEmployee = Schemas['HourPolicyEmployee'];
export type HourPolicyEmployeePage = Schemas['HourPolicyEmployeePage'];
export interface HourPolicyEmployeeQuery {
  policy_id?: string;
  q?: string;
  limit?: number;
  cursor?: string;
}

/** An employee and his social insurance in the month his pay group runs next (T-0291 S-B). */
export type InsurancePerson = Schemas['InsurancePerson'];
export type InsuranceIssue = Schemas['InsuranceIssue'];
/** One value of each; what is left out is not asked for. */
export interface InsurancePeopleQuery {
  legal_entity_id?: string;
  q?: string;
  nationality_group?: 'SAUDI' | 'GCC' | 'OTHER';
  regime?: Schemas['GosiRegime'];
  registered?: 'YES' | 'NO' | 'NOT_RECORDED';
  basis?: Schemas['GosiBasis'];
  case?: 'ACTIVE' | 'PENSIONER' | 'NOT_RECORDED';
  issue?: InsuranceIssue;
  limit?: number;
  cursor?: string;
}

/** The business trip policies of the company (T-0283). */
export type TripPolicy = Schemas['TripPolicy'];
export type TripPolicySummary = Schemas['TripPolicySummary'];
export type TripPolicyList = Schemas['TripPolicyList'];
export type TripPolicyInput = Schemas['TripPolicyInput'];
export type TripPolicyUpdate = Schemas['TripPolicyUpdate'];
export type TripDestinationInput = Schemas['TripDestinationInput'];
export type TripStayBasis = Schemas['TripStayBasis'];
export type TripCity = Schemas['TripCity'];
export type TripCandidate = Schemas['TripCandidate'];
export type TripCandidatePage = Schemas['TripCandidatePage'];
export interface TripCandidateQuery {
  policy_id?: string;
  q?: string;
  work_location_id?: string;
  org_unit_id?: string;
  grade_id?: string;
  position_id?: string;
  legal_entity_id?: string;
  limit?: number;
  cursor?: string;
}
