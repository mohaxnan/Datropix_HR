import type { LateLeave } from '@/modules/payroll/lateLeave/lateLeaveModel';
import type { Schemas } from '@datropix/api-client';
import { todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { isAllowance } from '@/modules/payroll/groupedTable';
import { type Parted, comparedCode, ENTRY_TYPES, OTHER_ENTRY_CODE, isOtherEntryCode, itemKey, mustRecalculate, partOf } from '@/modules/payroll/payrollModel';
import type {
  CarriedLine,
  ComparisonItem,
  EmployeePay,
  EntryKind,
  EntryName,
  PayComponent,
  PayComponentInput,
  PayHistory,
  PayLine,
  PayrollRun,
  PayrollRunDeletion,
  PayrollRunInput,
  Payslip,
  EntryPaymentWay,
  PayslipEmployee,
  RunColumn,
  RunColumnGroup,
  RunGroupTotals,
  RunEntry,
  RunEntriesInput,
  RunEntryInput,
  RunEntryUpdate,
  RunTableInput,
  UnpaidDays,
} from '@/modules/payroll/payrollTypes';
import { START_WAYS, waysInput } from '@/modules/payroll/paySettings/items/additionWays';
import { createEntryFileHandlers } from './entryFileHandlers';
import { noteCount, runNotesHandlers } from './runNotesMock';
import { type MonthMock, createPayrollMonthHandlers } from './payrollMonthHandlers';
import type { OpenDifference } from '@/modules/payroll/waiting/waitingModel';
import { type AttendanceMock, acceptUnconfirmed, attendanceOf, attendanceRefusal, createAttendanceMock, markOutdated, paidTwice, runAttendanceHandlers, sheetMoved, unconfirmedFacts } from './runAttendanceMock';
import { type MockEntryName, companyNameHandlers, legalWarnings } from './companyNameHandlers';
import { type StoredCorrection, correctionLines, correctionsByHand, correctionsIn, createCorrectionHandlers } from './correctionHandlers';
import { type LawMock, createLawMock, lawHandlers, lockOverHalf, sendingStops } from './sendingStopsMock';
import { type OutsideMock, createOutsideMock, outsidePaymentHandlers } from './outsidePaymentsMock';
import { transferHandlers } from './transfersMock';
import { type MockPlace, paymentHandlers, paymentOfSlip, trackRun } from './paymentsMock';
import { createLateJoinerHandlers, earlierMonthLines } from './lateJoinerHandlers';
import { type ReopenMock, createReopenHandlers, createReopenMock } from './payrollReopenHandlers';
import { createCalcSettingsHandlers, dayRulesOf } from './calcSettingsMock';
import { writeDatesAtLock } from './payGroupPageMock';
import { createPayGroupHandlers, defaultGroupOf, groupIdOfRun, groupOfEmployee, payGroupsOf, refuseAfterUnrunMonth, runGroupFields, runPaysEmployee } from './payGroupsMock';
import { createTrialHandlers } from './payrollTrialHandlers';
import { type EntryHistoryMock, createEntryHistoryMock, entryHistoryHandlers, noteEntry, reasonProblem } from './payrollEntryHistoryMock';
import { createPayrollExportHandlers, paidTo, peopleShares } from './payrollExportMock';
import { overtimeFormula } from './attendanceItemsMock';
import { overtimeByFormula, overtimeWays, paidAllowances, waysOfItem } from './formulaMock';
import { createSalaryChangeHandlers, payOn } from './salaryChangeMock';
import { createSkipHandlers } from './payrollSkipHandlers';
import type { RunLoans } from './runLoans';
import { mask, storedDetails } from './payrollDetailsMock';
import { type PayItemsMock, allowanceNamed, allowanceStopped, createPayItemsMock, hasAllowanceCode, hasOwnInstead, itemsNobodyHas, payItemHandlers, readyStopped } from './payItemHandlers';
import { type TicketsMock, createTicketsMock, ticketPolicyHandlers } from './ticketPolicyHandlers';
import { type HoursMock, createHoursMock, hourPolicyHandlers } from './hourPolicyHandlers';
import { type InsurancePeopleMock, createInsurancePeopleMock, insurancePeopleHandlers } from './insurancePeopleMock';
import { type TripsMock, createTripsMock, tripPeople, tripPolicyHandlers } from './tripPolicyHandlers';
import { rowLoanTypes, withLoanTypes } from './loanColumns';
import { listedName, matchKey, nameRefusal, printedName, takenBySystem } from './entryNames';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type { SalaryChangeOfMonth } from '@/modules/payroll/run/changesInMonth';
import { byHandSums } from '@/modules/payroll/overtimeHours';
import { type ApprovalsDb, submitMockRequest } from './approvalsHandlers';
import type { FilesDb } from './filesHandlers';
import { MOCK_LEGAL_ENTITIES, type PeopleDb, createPeopleDb } from './peopleData';
import { LIMITED as HOLD_LIMITED, createSalaryHoldHandlers, exclusionsOf, heldAmountField, withhold } from './salaryHoldsMock';

/**
 * MSW handlers for the T-0121 payroll API (paths and shapes of `backend/bins/api/src/routes/payroll.rs`):
 * pay components, runs per legal entity + month (DRAFT → CALCULATED → REVIEWED → APPROVED → LOCKED),
 * one-off entries, a SIMPLIFIED calculation (contract + recurring + entries + overtime Art. 107 +
 * GOSI 9.75 % / 11.75 % Saudi, 2 % employer non-Saudi), payslips, comparison, WPS file. Synthetic only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;
/** GOSI wage cap: 45,000 SAR. */
const GOSI_CAP = 4_500_000;

/** Shown by the deletion of a run; a later run of the same people notices them. */
export type HeldByRun = Partial<Record<'loan_installments' | 'loan_payouts' | 'penalties' | 'refunds' | 'corrections' | 'attendance_differences', number>>;

export interface PayrollDb {
  /** What became of the months of a raise whose past is not paid; put in by the test, else from the runs. */
  unpaidMonths?: Schemas['RaiseWithoutPastMonth'][];
  /** Who entered a change of the pay inside a month, for the one payslip; put in by the test. */
  salaryRecords?: (employeeId: string, change: SalaryChangeOfMonth) => SalaryChangeOfMonth['recorded'];
  /** Months whose runs were locked without somebody who had joined (T-0280 S7). */
  lateJoiners?: Schemas['PayrollLateJoiner'][];
  /** Who was moved into the group of his run this month, and from which (T-0280 S5). */
  movedFrom?: Map<string, NonNullable<PayslipEmployee['moved_from_group']>>;
  /** Who is on annual leave in the month, in hundredths of a day (T-0280 S7). Shown apart only when the run's rules say so. */
  annualLeave?: Map<string, number>;
  /** Who started inside the month, and how many days of it he was not here yet (T-0278). Shown apart only when the run's rules say so. */
  daysBeforeJoining?: Map<string, number>;
  /** The uploaded files (`filesHandlers`), when the screen shows the files of the entries. */
  files: FilesDb | null;
  people: PeopleDb;
  components: PayComponent[];
  runs: PayrollRun[];
  entries: RunEntry[];
  /** The entry saved with each `idempotency_key`, and what was sent (q406-1). */
  entryKeys: Map<string, { entry: RunEntry; sent: string }>;
  /** The same for an entry of several employees (T-0198 item 2). */
  bulkKeys: Map<string, { entries: RunEntry[]; sent: string }>;
  /** The names of additions and deductions this company remembers (T-0180), newest last. */
  entryNames: MockEntryName[];
  /** What the company changed about its allowances and the ready types (T-0280 S2). */
  payItems: PayItemsMock;
  tickets: TicketsMock;
  trips: TripsMock;
  hours: HoursMock;
  insurance: InsurancePeopleMock;
  /** false: nobody has a punch in any month, so every payslip carries NO_ATTENDANCE_RECORDED (T-0182). */
  attendanceRecorded: boolean;
  /** Where the runs take attendance from, and what the sheet pays (T-0149). */
  attendance: AttendanceMock;
  payslips: Map<string, Payslip[]>;
  /** The reader does not see the employee files of the whole company: no masked numbers are sent (T-0278 S11). */
  hidesIdentity?: boolean;
  /** Employees whose stored numbers cannot be read. */
  damagedIdentity?: ReadonlySet<string>;
  /** Locked runs whose payments are followed, and the payment of each payslip (T-0150, `paymentsMock`). */
  tracked: Set<string>;
  places: Map<string, MockPlace>;
  /** What was paid by hand outside locked runs (T-0280 S3m-3, `outsidePaymentsMock`). */
  outside: OutsideMock;
  /** What was sent with each `idempotency_key` of a payment. */
  paymentKeys: Map<string, string>;
  /** The exemption from paying through a bank is recorded in the settings (T-0229). */
  cashExempt: boolean;
  /** What stops a run, court decisions and consents (T-0229, `sendingStopsMock`). */
  law: LawMock;
  /** Amounts the legal caps carry to next month, per employee (T-0125; set by tests / the demo). */
  carried: Map<string, CarriedLine[]>;
  /** Employee id → days not paid in full, as the next calculation writes them (T-0198d). */
  unpaid: Map<string, UnpaidDays[]>;
  today: string;
  seq: number;
  /** The approvals mock the runs are sent to ({@link linkPayrollApprovals}); unset = a made-up request id. */
  approvals?: ApprovalsDb;
  /** Employees who cannot answer themselves whether their salary arrived (T-0150). */
  withoutLogin?: Set<string>;
  /** The corrections of locked payslips (T-0203), the first one first. */
  fixes: StoredCorrection[];
  /** Changed days of a confirmed sheet, by employee id: what a correction says about them (T-0149). */
  sheetDifferences?: Map<string, { waiting: number; added: number }>;
  /** The caller's own employee: he never corrects his own payslip. */
  myEmployeeId?: string;
  /** What a run holds of other modules, by run id: free again when it is deleted (T-0226). */
  held?: Map<string, HeldByRun>;
  /** What the check before the month finds beside the payslips (`payrollMonthHandlers`, T-0202). */
  month?: MonthMock;
  /** Attendance differences no locked salary has settled, the oldest day first (`payrollMonthHandlers`, T-0231). */
  openDifferences?: OpenDifference[];
  /** Locked payslips that took another unpaid leave than is right now (T-0294); none unless a test or the demo sets them. */
  lateLeave?: LateLeave[];
  /** Reopenings of locked runs: the right, the copied payslips and the audit entries (`payrollReopenHandlers`, T-0244 S2). */
  reopen: ReopenMock;
  /** Who entered, changed and deleted what, and the records behind the amounts of other modules (T-0278 S3). */
  history: EntryHistoryMock;
  /** The loans of the people (T-0279, `linkRunLoans`); unset = no run deducts one. */
  loans?: RunLoans;
}

function newRun(db: PayrollDb, legalEntityId: string, month: string): PayrollRun {
  const [y, m] = month.split('-').map(Number) as [number, number];
  const last = new Date(Date.UTC(y, m, 0)).getUTCDate();
  return {
    id: uuid('90000000', ++db.seq),
    legal_entity_id: legalEntityId,
    month,
    period_start: `${month}-01`,
    period_end: `${month}-${String(last).padStart(2, '0')}`,
    status: 'DRAFT',
    approval_request_id: null,
    employee_count: 0,
    gross_total: 0,
    deduction_total: 0,
    net_total: 0,
    employer_contribution_total: 0,
    warning_count: 0,
    calculated_at: null,
    reviewed_at: null,
    approved_at: null,
    locked_at: null,
    created_at: T0,
    needs_recalculation: false,
    reopen_count: 0,
    reopened_at: null,
    wps_exported_at: null,
    is_trial: false,
    skip_reason: null,
    skipped_at: null,
    // T-0250 S1: the run of a legal entity is the run of its default pay group.
    ...runGroupFields(db, legalEntityId),
    // T-0251 S1: taken from the calculation settings of its group when it is opened, and kept.
    day_rules: dayRulesOf(db, defaultGroupOf(db, legalEntityId).id),
  };
}

/**
 * Now, but always after `last`. The order of entries and calculations decides what is marked as not
 * calculated; the server counts microseconds, the browser's clock gives two quick calls one millisecond.
 */
const nowAfter = (last: string | null | undefined) => new Date(Math.max(Date.now(), last ? Date.parse(last) + 1 : 0)).toISOString();

/** How many files of an entry are in one of these states. */
const filesOf = (db: PayrollDb, entry: RunEntry, ...states: string[]) =>
  (db.files?.files ?? []).filter(({ record }) => record.owner_id === entry.id && states.includes(record.status)).length;
const shown = (db: PayrollDb, entry: RunEntry): RunEntry => ({
  ...entry,
  file_count: filesOf(db, entry, 'QUARANTINED', 'CLEAN'),
  unusable_file_count: filesOf(db, entry, 'INFECTED', 'SCAN_FAILED'),
});

/** A fresh data set: TRANSPORT for every other employee; last month LOCKED, this month a DRAFT (first entity). */
export function createPayrollDb({
  people = createPeopleDb(),
  today = todayCivilDate(),
  withRuns = true,
  files = null,
}: { people?: PeopleDb; today?: string; withRuns?: boolean; files?: FilesDb | null } = {}): PayrollDb {
  const db: PayrollDb = { files, people, components: [], runs: [], entries: [], entryKeys: new Map(), bulkKeys: new Map(), entryNames: [], payItems: createPayItemsMock(), tickets: createTicketsMock(), trips: createTripsMock(), hours: createHoursMock(), insurance: createInsurancePeopleMock(), attendanceRecorded: true, fixes: [], attendance: createAttendanceMock(), payslips: new Map(), tracked: new Set(), places: new Map(), paymentKeys: new Map(), cashExempt: false, law: createLawMock(), carried: new Map(), unpaid: new Map(), today, seq: 0, history: createEntryHistoryMock(), reopen: createReopenMock(), outside: createOutsideMock(), annualLeave: new Map(people.employees.slice(2, 3).map(({ id }) => [id, 350])) };
  people.employees.forEach((employee, i) => {
    if (i % 2 === 0) {
      db.components.push({
        id: uuid('91000000', i + 1),
        employee_id: employee.id,
        code: 'TRANSPORT',
        name_ar: 'بدل مواصلات',
        name_en: 'Transportation',
        amount: 50_000,
        effective_from: '2026-01-01',
        effective_to: null,
        created_at: T0,
      });
    }
  });
  if (!withRuns) return db;
  const entity = people.employees[0]?.legal_entity_id;
  if (!entity) return db;
  const previous = newRun(db, entity, shiftMonth(monthOf(today), -1));
  db.runs.push(previous);
  calculate(db, previous);
  // Locked on the last day of its own month, whatever today is: a fixed day is wrong as soon as the month changes.
  const lockedAt = `${previous.period_end}T07:00:00Z`;
  Object.assign(previous, { status: 'LOCKED', reviewed_at: lockedAt, approved_at: lockedAt, locked_at: lockedAt, approval_request_id: uuid('92000000', 1) });
  // This month: one raise (the 2nd employee) so the comparison has a change to show.
  const second = people.employees[1];
  if (second) {
    db.components.push({
      id: uuid('91000000', 999),
      employee_id: second.id,
      code: 'PHONE',
      name_ar: 'بدل الاتصال',
      name_en: 'Phone allowance',
      amount: 30_000,
      effective_from: `${monthOf(today)}-01`,
      effective_to: null,
      created_at: T0,
    });
  }
  db.runs.push(newRun(db, entity, monthOf(today)));
  return db;
}

export function contractOf(db: PayrollDb, employeeId: string) {
  const contracts = db.people.contracts.get(employeeId) ?? [];
  return contracts[contracts.length - 1] ?? null;
}

function componentsIn(db: PayrollDb, employeeId: string, from: string, to: string) {
  return db.components.filter(
    (component) => component.employee_id === employeeId && component.effective_from <= to && (!component.effective_to || component.effective_to >= from),
  );
}

/** Integer halalas: round half up. */
const round = (value: number) => Math.round(value);

/** Who the run pays: active employees of its legal entity whom its pay group holds in its month (simplified). */
export function paidIn(db: PayrollDb, run: PayrollRun) {
  return db.people.employees.filter(
    (employee) => employee.legal_entity_id === run.legal_entity_id && employee.status === 'ACTIVE' && runPaysEmployee(db, run, employee.id),
  );
}

/** As `run_delete.rs`: what goes, what is free again, and the later runs that notice it. */
function deletionOf(db: PayrollDb, run: PayrollRun): PayrollRunDeletion {
  const entries = db.entries.filter((entry) => entry.run_id === run.id);
  const held = { loan_installments: 0, loan_payouts: db.loans?.payouts(run.id) ?? 0, penalties: 0, refunds: 0, corrections: correctionsIn(db, run.id), ...db.held?.get(run.id) };
  const touches = Object.values(held).some((n) => n > 0);
  const people = db.payslips.get(run.id) ?? [];
  return {
    run_id: run.id,
    legal_entity_id: run.legal_entity_id,
    month: run.month,
    status: run.status,
    people: people.length,
    entries: entries.length,
    files: entries.reduce((sum, entry) => sum + filesOf(db, entry, 'QUARANTINED', 'CLEAN', 'INFECTED', 'SCAN_FAILED'), 0),
    ...held,
    later_runs: db.runs
      .filter((later) => touches && later.month > run.month && later.status !== 'LOCKED' && (db.payslips.get(later.id) ?? []).length > 0)
      .sort((a, b) => a.month.localeCompare(b.month))
      .map((later) => ({ run_id: later.id, legal_entity_id: later.legal_entity_id, month: later.month, status: later.status, people: 1 })),
  };
}

/** An entry was added or deleted: a CALCULATED run is out of date until it is calculated again (T-0168 G2). */
function entriesChanged(run: PayrollRun) {
  if (run.status === 'CALCULATED') Object.assign(run, { needs_recalculation: true, recalculation: 'NEEDED' } satisfies Partial<PayrollRun>);
}

/** `GET …/pay-history`: his months of one year, newest first, with the total of the LOCKED ones (T-0168 G1). */
function payHistory(db: PayrollDb, employeeId: string, wanted: number | null): PayHistory {
  const all = db.runs
    .map((run) => ({
      run,
      slip: db.payslips.get(run.id)?.find((slip) => slip.employee_id === employeeId) ?? null,
      entries: db.entries.filter((entry) => entry.run_id === run.id && entry.employee_id === employeeId).map((entry) => shown(db, entry)),
    }))
    .filter(({ slip, entries }) => slip || entries.length > 0)
    .sort((a, b) => b.run.month.localeCompare(a.run.month));
  const yearOf = (month: string) => Number(month.slice(0, 4));
  const years = [...new Set(all.map(({ run }) => yearOf(run.month)))];
  const year = wanted ?? years[0] ?? yearOf(db.today);
  const ofYear = all.filter(({ run }) => yearOf(run.month) === year);
  const locked = ofYear.flatMap(({ run, slip }) => (run.status === 'LOCKED' && slip ? [slip] : []));
  const sum = (pick: (slip: Payslip) => number) => locked.reduce((total, slip) => total + pick(slip), 0);
  return {
    employee_id: employeeId,
    year,
    years,
    months: ofYear.map(({ run, slip, entries }) => ({
      run_id: run.id,
      legal_entity_id: run.legal_entity_id,
      month: run.month,
      period_start: run.period_start,
      period_end: run.period_end,
      status: run.status,
      needs_recalculation: run.needs_recalculation,
      locked_at: run.locked_at,
      payslip: slip && {
        payslip_id: slip.id,
        gross_amount: slip.gross_amount,
        deduction_amount: slip.deduction_amount,
        net_amount: slip.net_amount,
        warnings: slip.warnings,
      },
      ...(slip ? { payment: paymentOfSlip(db, run, slip) } : {}),
      entries,
    })),
    locked_totals: {
      months: locked.length,
      gross_amount: sum((slip) => slip.gross_amount),
      deduction_amount: sum((slip) => slip.deduction_amount),
      net_amount: sum((slip) => slip.net_amount),
    },
  };
}

/** The days before joining of each fixed item, below zero (`fixed_lines` in calc.rs), by the days of the month or by 30. What a formula gives has none. */
function beforeJoining(lines: readonly PayLine[], run: PayrollRun, days: number): PayLine[] {
  if (run.day_rules?.joiner_difference !== 'OWN_LINES' || days === 0) return [];
  const of = run.day_rules.proration === 'DAYS_BEFORE_JOINING' ? 30 : Number(run.period_end.slice(8));
  return lines.flatMap(({ code, amount, formula }): PayLine[] =>
    formula ? [] : [{ code: code === 'BASIC' ? 'JOINER_DIFFERENCE_BASIC' : 'JOINER_DIFFERENCE_ALLOWANCE', kind: 'EARNING', of_code: code, amount: -Math.round((amount * days) / of), quantity: days, unit: 'DAYS', rate_bp: null }],
  );
}

/** The days of annual leave out of each fixed item, on lines of their own after them (`leave_lines` in calc.rs). What a formula gives stays one line. */
function showLeave(lines: PayLine[], run: PayrollRun, x100: number) {
  if (run.day_rules?.paid_leave_difference !== 'OWN_LINES' || x100 === 0) return;
  const days = { quantity: Math.floor(x100 / 100), unit: 'DAYS' as const, ...(x100 % 100 === 0 ? {} : { quantity_x100: x100 }) };
  const apart = lines.flatMap((line): PayLine[] => {
    if (line.formula) return [];
    const amount = Math.min(line.amount, Math.round((line.amount * x100) / 3000));
    const { code } = line;
    line.amount -= amount;
    return [{ code: code === 'BASIC' ? 'PAID_LEAVE_BASIC' : 'PAID_LEAVE_ALLOWANCE', kind: 'EARNING', of_code: code, amount, rate_bp: null, ...days }];
  });
  lines.push(...apart);
}

/** `gosi::of_person` (T-0291): what the facts recorded in his file leave of the usual shares, and whether they say it all. The mock knows one law. */
function insuranceOf(db: PayrollDb, { id, nationality, birth_date }: PeopleDb['employees'][number], from: string): Pick<Payslip['facts'], 'gosi_basis' | 'gosi_reduction'> {
  const facts = storedDetails(db.people, id);
  if (facts.gosi_registered === false) return { gosi_basis: 'RECORDED', gosi_reduction: 'NOT_REGISTERED' };
  const saudi = nationality === 'SAU';
  const gosi_basis = facts.gosi_registered !== null && (!saudi || facts.gosi_prior_periods !== null) ? 'RECORDED' : 'ASSUMED';
  if (!saudi || facts.gosi_case !== 'PENSIONER') return { gosi_basis };
  const born = birth_date?.gregorian;
  const ofAge = born ? `${Number(born.slice(0, 4)) + 60}${born.slice(4)}` <= from : false;
  return ofAge ? { gosi_basis, gosi_reduction: 'HAZARDS_ONLY' } : { gosi_basis: 'ASSUMED' };
}

/** The shares of a Saudi by branch: the annuities take what the rounding of the others leaves. */
function branchesOf(wage: number, employee: number, employer: number): Schemas['PayslipInsuranceBranch'][] {
  const [saned, hazards] = [round((wage * 75) / 10_000), round((wage * 200) / 10_000)];
  return [
    { branch: 'ANNUITIES', employee_share: employee - saned, employer_share: employer - saned - hazards },
    { branch: 'SANED', employee_share: saned, employer_share: saned },
    { branch: 'HAZARDS', employee_share: 0, employer_share: hazards },
  ];
}

type WageStretch = Schemas['WageStretch'];
/** The days before a salary change inside the month, on lines of their own (`salary_change_lines` in calc.rs). Basic salary, housing and the other allowances of the contract only. */
function showChange(db: PayrollDb, lines: PayLine[], run: PayrollRun, stored: Parameters<typeof payOn>[1], now: ReturnType<typeof payOn>): WageStretch[] {
  if (run.day_rules?.salary_change_in_month !== 'FROM_ITS_DAY') return [];
  const length = Number(run.period_end.slice(8));
  const pays = Array.from({ length }, (_, day) => payOn(db.people, stored, `${run.month}-${String(day + 1).padStart(2, '0')}`));
  for (const [code, part] of [['BASIC', 'basic_salary'], ['HOUSING', 'housing_allowance'], ['OTHER', 'other_allowances']] as const) {
    if (lines.some((line) => line.code === code && line.formula)) continue;
    const moved = pays.map((pay) => pay[part] - now[part]).filter((one) => one !== 0);
    const amount = Math.round(moved.reduce((sum, one) => sum + one, 0) / length);
    if (amount !== 0) lines.push({ code: code === 'BASIC' ? 'SALARY_CHANGE_BASIC' : 'SALARY_CHANGE_ALLOWANCE', kind: 'EARNING', of_code: code, amount, quantity: moved.length, unit: 'DAYS', rate_bp: null });
  }
  // The days of each pay, in their order; nothing when it is the same all month.
  const stretches: WageStretch[] = [];
  for (const pay of pays) {
    const monthly_wage = pay.basic_salary + pay.housing_allowance + pay.other_allowances;
    const last = stretches.at(-1);
    if (last && last.monthly_basic === pay.basic_salary && last.monthly_wage === monthly_wage) last.days++;
    else stretches.push({ days: 1, monthly_basic: pay.basic_salary, monthly_wage, days_wage: monthly_wage });
  }
  return stretches.length > 1 ? stretches : [];
}

/** The changes themselves, oldest first; who entered them is in the one payslip only, and only where a salary change did. */
function changesInMonth(db: PayrollDb, run: PayrollRun, stored: Parameters<typeof payOn>[1]): SalaryChangeOfMonth[] {
  if (run.day_rules?.salary_change_in_month !== 'FROM_ITS_DAY') return [];
  const day = (no: number) => `${run.month}-${String(no).padStart(2, '0')}`;
  const sum = (pay: ReturnType<typeof payOn>) => pay.basic_salary + pay.housing_allowance + pay.other_allowances;
  const changes: SalaryChangeOfMonth[] = [];
  let since = 1;
  for (let no = 2; no <= Number(run.period_end.slice(8)); no++) {
    const [before, now] = [payOn(db.people, stored, day(no - 1)), payOn(db.people, stored, day(no))];
    const items = ([['BASIC', 'basic_salary'], ['HOUSING', 'housing_allowance'], ['OTHER', 'other_allowances']] as const)
      .filter(([, part]) => before[part] !== now[part])
      .map(([code, part]) => ({ code, name_ar: null, name_en: null, before: before[part], now: now[part] }));
    if (items.length === 0) continue;
    changes.push({ effective_from: day(no), days: no - since, days_without_contract: 0, monthly_wage_before: sum(before), monthly_wage_now: sum(now), items, recorded: [] });
    since = no;
  }
  return changes;
}

export function calculate(db: PayrollDb, run: PayrollRun) {
  // An open run that was never locked takes the day basis and the part month of today (T-0286).
  if (run.day_rules && run.pay_group_id && !run.locked_at) {
    const { day_basis, proration, worked_days } = dayRulesOf(db, run.pay_group_id);
    run.day_rules = { ...run.day_rules, day_basis, proration, worked_days };
  }
  const slips: Payslip[] = [];
  const employees = paidIn(db, run);
  for (const employee of employees) {
    const stored = contractOf(db, employee.id);
    if (!stored) continue;
    // The month is paid whole by what is in force on its last day (T-0278 S0).
    const contract = { ...stored, ...payOn(db.people, stored, run.period_end) };
    const lines: PayLine[] = [];
    const earn = (code: string, amount: number, quantity: number | null = null, unit: PayLine['unit'] = null, name = {}) =>
      amount > 0 && lines.push({ code, kind: 'EARNING', ...name, amount, quantity, unit, rate_bp: null });
    earn('BASIC', contract.basic_salary);
    const entered = new Map<string, number>();
    for (const { code, amount } of componentsIn(db, employee.id, run.period_end, run.period_end)) entered.set(code, (entered.get(code) ?? 0) + amount);
    const nameOf = (code: string) => {
      const named = db.components.find((one) => one.code === code) ?? printedName(code);
      return { name_ar: named.name_ar, name_en: named.name_en ?? named.name_ar };
    };
    const { paid, stops } = paidAllowances(db, { period_end: run.period_end, pay_group_id: groupIdOfRun(db, run) }, contract, entered, nameOf);
    const pay = ({ code, halalas, formula }: (typeof paid)[number]) =>
      formula ? lines.push({ code, kind: 'EARNING', amount: halalas, quantity: null, unit: null, rate_bp: null, formula }) : earn(code, halalas);
    for (const one of paid) if (one.code === 'HOUSING') pay(one);
    earn('OTHER', contract.other_allowances);
    for (const one of paid) if (one.code !== 'HOUSING') pay(one);
    const late = db.daysBeforeJoining?.get(employee.id) ?? 0;
    const beforeStart = beforeJoining(lines, run, late);
    showLeave(lines, run, db.annualLeave?.get(employee.id) ?? 0);
    lines.push(...beforeStart);
    const stretches = showChange(db, lines, run, stored, contract);
    const salaryChanges = changesInMonth(db, run, stored);
    const entries = db.entries.filter((entry) => entry.run_id === run.id && entry.employee_id === employee.id);
    let overtimeMinutes = 0;
    /** Of these, entered to be paid by hand. */
    let enteredByHand = 0;
    const monthly =
      contract.basic_salary +
      contract.housing_allowance +
      contract.other_allowances +
      componentsIn(db, employee.id, run.period_end, run.period_end).reduce((sum, component) => sum + component.amount, 0);
    const outside: NonNullable<Payslip['facts']['outside_run']> = [];
    const byHand = { ADDITION: { days: 0, amount: 0 }, DEDUCTION: { days: 0, amount: 0 } };
    for (const entry of entries) {
      const name = freeName(entry);
      // Paid by hand: in no line and no total (T-0280 S3f).
      if (entry.payment_way === 'OUTSIDE_RUN' && entry.kind === 'OVERTIME') {
        overtimeMinutes += entry.overtime_minutes ?? 0;
        enteredByHand += entry.overtime_minutes ?? 0;
        continue;
      }
      if (entry.payment_way === 'OUTSIDE_RUN') {
        const own = printedName(entry.code);
        outside.push({ code: entry.code, name_ar: entry.name_ar ?? own.name_ar, name_en: entry.name_en ?? (entry.name_ar || (own.name_en ?? own.name_ar)), amount: entry.amount ?? 0 });
        continue;
      }
      if (entry.days && entry.kind !== 'OVERTIME') {
        const amount = round((monthly / 30) * entry.days);
        byHand[entry.kind].days += entry.days;
        byHand[entry.kind].amount += amount;
        lines.push({ code: entry.code, kind: entry.kind === 'ADDITION' ? 'EARNING' : 'DEDUCTION', amount, quantity: entry.days, unit: 'DAYS', rate_bp: null });
        continue;
      }
      if (entry.kind === 'OVERTIME') overtimeMinutes += entry.overtime_minutes ?? 0;
      else if (entry.kind === 'ADDITION') earn(entry.code, entry.amount ?? 0, null, null, name);
      else lines.push({ code: entry.code, kind: 'DEDUCTION', ...name, amount: entry.amount ?? 0, quantity: null, unit: null, rate_bp: null });
    }
    const attended = attendanceOf(db, run, employee.id, { overtime: overtimeMinutes, daysAdded: byHand.ADDITION.days });
    // The hours of the sheet take the default way of overtime (T-0280 S3o).
    const sheetByHand = overtimeWays(db.payItems, groupIdOfRun(db, run) ?? '').default === 'OUTSIDE_RUN';
    const handMinutes = enteredByHand + (sheetByHand ? attended.minutes : 0);
    const paidMinutes = overtimeMinutes + attended.minutes - handMinutes;
    /** What so many minutes of overtime of this month come to, as a line. */
    const overtimeLine = (minutes: number): PayLine => {
      // Art. 107: hourly total wage + 50 % of the hourly basic, on 30 days × 8 hours.
      const halves = monthly * 2 + contract.basic_salary;
      const least = round((halves * minutes) / (2 * 240 * 60));
      const written = overtimeFormula(db.payItems, groupIdOfRun(db, run) ?? '');
      const by = written && overtimeByFormula(db, written, { wage: monthly, basic: contract.basic_salary, minutes, least, nameOf, amountOf: (code) => paid.find((one) => one.code === code)?.halalas ?? 0 });
      return {
        code: 'OVERTIME',
        kind: 'EARNING',
        amount: by?.amount ?? least,
        ...(by ? { formula: by.formula } : {}),
        quantity: minutes,
        unit: 'MINUTES',
        rate_bp: null,
        overtime: {
          day_rule: 'EIGHT_OR_CONTRACT',
          month_days: 30,
          day_minutes: 480,
          monthly_wage: monthly,
          monthly_basic: contract.basic_salary,
          hourly_wage: round(monthly / 240),
          hourly_basic: round(contract.basic_salary / 240),
          premium_bp: 5000,
          hour_amount: by ? round((by.amount * 60) / minutes) : round(halves / 480),
          ...(by ? { whole_formula: true } : {}),
        },
      };
    };
    const inRun = paidMinutes > 0 ? overtimeLine(paidMinutes) : null;
    if (inRun) lines.push(inRun);
    if (handMinutes > 0) {
      // What all hours come to, less those in the run (`EmployeeMonth::overtime_by_hand`).
      const all = overtimeLine(paidMinutes + handMinutes);
      outside.push({ code: 'OVERTIME', ...printedOvertime, amount: Math.max(0, all.amount - (inRun?.amount ?? 0)), minutes: handMinutes, overtime: all.overtime, ...(all.formula ? { formula: all.formula } : {}) });
    }
    for (const { month, by_hand } of attended.facts.differences) {
      if (by_hand) outside.push({ code: `ATTENDANCE_DIFFERENCE_${month.replace('-', '_')}`, name_ar: `فرق حضور ${month}`, name_en: `Attendance difference, ${month}`, amount: by_hand });
    }
    outside.push(...correctionsByHand(db, run, employee.id));
    const byHandToo = sheetByHand && attended.minutes > 0;
    if (byHandToo || stretches.length > 0) attended.facts.rates = { monthly_basic: contract.basic_salary, monthly_wage: monthly, ...(byHandToo ? { overtime_by_hand: true } : {}), ...(stretches.length > 0 ? { stretches } : {}), overtime_day: 'EIGHT_OR_CONTRACT', weekly_hours: 48, work_days_per_week: 6 };
    lines.push(...attended.lines, ...correctionLines(db, run, employee.id));
    // The amounts of other modules, each with its record (T-0278 S3).
    const sources = [...(db.history.sources.get(employee.id) ?? []), ...(db.loans?.take(run, employee.id) ?? [])];
    for (const code of new Set(sources.map((source) => source.code))) {
      const amount = sources.reduce((sum, source) => sum + (source.code === code ? (source.amount ?? 0) : 0), 0);
      lines.push({ code, kind: code === 'DISCIPLINARY_REFUND' ? 'EARNING' : 'DEDUCTION', amount, quantity: null, unit: null, rate_bp: null });
    }
    const saudi = employee.nationality === 'SAU';
    const gosiWage = Math.min(contract.basic_salary + contract.housing_allowance, GOSI_CAP);
    const insurance = insuranceOf(db, employee, run.period_start);
    const pays = saudi && insurance.gosi_reduction === undefined;
    const ownShare = pays ? round((gosiWage * 975) / 10_000) : 0;
    if (pays) lines.push({ code: 'GOSI_EMPLOYEE', kind: 'DEDUCTION', amount: ownShare, quantity: null, unit: null, rate_bp: 975 });
    const insured = insurance.gosi_reduction !== 'NOT_REGISTERED';
    if (insured)
      lines.push({
        code: 'GOSI_EMPLOYER',
        kind: 'EMPLOYER',
        amount: round((gosiWage * (pays ? 1175 : 200)) / 10_000),
        quantity: null,
        unit: null,
        rate_bp: pays ? 1175 : 200,
      });
    lines.push(...earlierMonthLines(db, employee.id));
    // A court-order hold keeps back its part after every other line (T-0244 S7).
    const holdLimited = withhold(db, run, employee.id, lines);
    // Last: no limit, share or hold counts a loan paid out with the run (T-0279 S5).
    const netBefore = lines.reduce((sum, line) => sum + (line.kind === 'EARNING' ? line.amount : line.kind === 'DEDUCTION' ? -line.amount : 0), 0);
    const payout = db.loans?.payOut(run, employee.id, netBefore >= 0 && !employee.end_date);
    lines.push(...(payout?.lines ?? []));
    sources.push(...(payout?.sources ?? []));
    const gross = lines.filter((line) => line.kind === 'EARNING').reduce((sum, line) => sum + line.amount, 0);
    const deductions = lines.filter((line) => line.kind === 'DEDUCTION').reduce((sum, line) => sum + line.amount, 0);
    const employer = lines.filter((line) => line.kind === 'EMPLOYER').reduce((sum, line) => sum + line.amount, 0);
    const days = Number(run.period_end.slice(8));
    const carried = db.carried.get(employee.id) ?? [];
    const unpaid = db.unpaid.get(employee.id) ?? [];
    const notPaid = unpaid.reduce((sum, item) => sum + (item.unpaid_bp === 10_000 ? item.days : 0), 0);
    const warnings: string[] = [...(employee.iban ? [] : ['NO_IBAN']), ...attended.warnings];
    const manual = entries.reduce((sum, entry) => sum + (entry.kind === 'DEDUCTION' ? (entry.amount ?? 0) : 0), 0);
    if (!db.attendanceRecorded) warnings.push('NO_ATTENDANCE_RECORDED');
    if (stops.length > 0) warnings.push('FORMULA_STOPPED');
    if (holdLimited) warnings.push(HOLD_LIMITED);
    if (payout?.waits) warnings.push('LOAN_PAYOUT_WAITS');
    if (manual > gross / 2) warnings.push('MANUAL_DEDUCTIONS_OVER_HALF_WAGE');
    if (byHand.DEDUCTION.days > 0 && unpaid.some(({ reason }) => reason === 'ABSENCE' || reason === 'UNPAID_LEAVE')) warnings.push('DEDUCTED_DAYS_MAY_REPEAT');
    if (carried.some((line) => line.reason === 'ART_70_MONTHLY_PENALTY_CAP')) warnings.push('PENALTIES_OVER_MONTHLY_CAP');
    if (carried.some((line) => line.reason === 'ART_93_HALF_WAGE_CAP')) warnings.push('DEDUCTIONS_OVER_HALF_WAGE');
    slips.push({
      id: uuid('93000000', ++db.seq),
      run_id: run.id,
      employee_id: employee.id,
      employee_code: employee.employee_code,
      gosi_regime: saudi ? 'SAUDI_LEGACY' : 'NON_SAUDI',
      days_in_period: days,
      employed_days: days,
      gross_amount: gross,
      deduction_amount: deductions,
      net_amount: gross - deductions,
      employer_contribution: employer,
      ...(insured ? { social_insurance: { insurable_wage: gosiWage, employee_share: ownShare, employer_share: employer, total: ownShare + employer, ...(pays ? { branches: branchesOf(gosiWage, ownShare, employer) } : {}) } } : {}),
      ...heldAmountField(lines),
      lines,
      facts: { absent_days: 0, late_minutes: 0, unpaid_leave_days: 0, overtime_minutes: overtimeMinutes, attendance_computed_to: null, words: 4, carried_forward: carried, attendance: attended.facts, ...insurance, ...(sources.length > 0 ? { sources } : {}), ...(stops.length > 0 ? { formula_stops: stops } : {}), ...(outside.length > 0 ? { outside_run: outside } : {}), ...(salaryChanges.length > 0 ? { salary_changes: salaryChanges } : {}), ...(beforeStart.length > 0 ? { employment: { first_day: `${run.month}-${String(late + 1).padStart(2, '0')}`, last_day: run.period_end, monthly_wage: monthly } } : {}) },
      work_days: {
        days_in_month: days,
        days_not_paid: notPaid,
        days_paid: days - notPaid + byHand.ADDITION.days - byHand.DEDUCTION.days,
        day_divisor: 30,
        unpaid,
        days_added: byHand.ADDITION.days,
        days_added_amount: byHand.ADDITION.amount,
        days_deducted: byHand.DEDUCTION.days,
        days_deducted_amount: byHand.DEDUCTION.amount,
      },
      warnings,
      component_names: [],
    });
  }
  slips.sort((a, b) => a.employee_code.localeCompare(b.employee_code));
  db.payslips.set(run.id, slips);
  Object.assign(run, {
    status: 'CALCULATED',
    employee_count: slips.length,
    gross_total: slips.reduce((sum, slip) => sum + slip.gross_amount, 0),
    deduction_total: slips.reduce((sum, slip) => sum + slip.deduction_amount, 0),
    net_total: slips.reduce((sum, slip) => sum + slip.net_amount, 0),
    employer_contribution_total: slips.reduce((sum, slip) => sum + slip.employer_contribution, 0),
    // The people with a warning, not the warnings (contract: "Payslips with at least one warning").
    warning_count: slips.filter((slip) => slip.warnings.length > 0).length,
    calculated_at: nowAfter(db.entries.filter((entry) => entry.run_id === run.id).map((entry) => entry.created_at).sort().at(-1)),
    needs_recalculation: false,
    recalculation: null,
    // Nobody in the run: no payment step, and it is still sent and locked (T-0250 S1).
    nobody_to_pay: slips.length === 0,
  } satisfies Partial<PayrollRun>);
}

/** As the server (T-0217): calculates once more, compares and takes it back. Empty = the payslips still hold. */
function inputsChanged(db: PayrollDb, run: PayrollRun): { field: string; code: string }[] {
  const stored = db.payslips.get(run.id);
  // A test that approves a run without calculating it.
  if (!stored) return [];
  const kept = { ...run };
  calculate(db, run);
  const now = db.payslips.get(run.id)!;
  db.payslips.set(run.id, stored);
  Object.assign(run, kept);
  const sum = (slip: Payslip, of: (line: PayLine) => boolean) => slip.lines.filter(of).reduce((total, line) => total + line.amount, 0);
  const isGosi = (line: PayLine) => line.code.startsWith('GOSI');
  const differs = (old: Payslip, next: Payslip, of: (line: PayLine) => boolean) => sum(old, of) !== sum(next, of);
  return [...new Set([...stored, ...now].map((slip) => slip.employee_code))].flatMap((code) => {
    const old = stored.find((slip) => slip.employee_code === code);
    const next = now.find((slip) => slip.employee_code === code);
    const detail = (reason: string) => ({ field: `employee:${code}`, code: reason });
    if (!old || !next) return [detail(old ? 'EMPLOYEE_REMOVED' : 'EMPLOYEE_ADDED')];
    if (differs(old, next, (line) => line.kind === 'EARNING')) return [detail('WAGE_CHANGED')];
    if (differs(old, next, isGosi)) return [detail('GOSI_CHANGED')];
    return differs(old, next, (line) => !isGosi(line)) ? [detail('PAY_CHANGED')] : [];
  });
}

const RUN_TYPE = 'payroll_run';

/**
 * Connects both mocks like the server (T-0185): sending a run creates a `payroll_run` request with its
 * facts, and the decision moves the run: approved → APPROVED; rejected, returned or cancelled → CALCULATED.
 * Only a REVIEWED run that still belongs to that request moves.
 */
export function linkPayrollApprovals(db: PayrollDb, approvals: ApprovalsDb): void {
  db.approvals = approvals;
  const type = { ...approvals.types[0]!, id: uuid('95000000', 1), code: RUN_TYPE, name_ar: 'اعتماد مسير الرواتب', name_en: 'Payroll run approval', module: 'payroll' };
  approvals.types.push(type);
  approvals.chains.push({
    ...approvals.chains[0]!,
    id: uuid('95000000', 2),
    request_type_id: type.id,
    name: 'Default',
    condition: null,
    steps: [{ actor: 'ROLE', role_code: 'owner', sla_days: 2, on_timeout: 'ESCALATE' }],
  });
  approvals.onClosed = (request) => {
    const run = request.request_type_code === RUN_TYPE ? db.runs.find((candidate) => candidate.id === request.entity_ref) : undefined;
    if (!run || run.status !== 'REVIEWED' || run.approval_request_id !== request.id) return;
    if (request.status === 'APPROVED') approveRun(db, run.id);
    else run.status = 'CALCULATED';
  };
}

/** Sends a run; the requester is `me` unless the caller says otherwise (a run someone else sent waits for me). */
export function sendRun(db: PayrollDb, run: PayrollRun, requester?: string): void {
  const approvals = db.approvals;
  const entity = MOCK_LEGAL_ENTITIES.find((candidate) => candidate.id === run.legal_entity_id)!;
  const outside = (db.payslips.get(run.id) ?? []).map(outsideOf).filter((amount) => amount > 0);
  const over = (db.payslips.get(run.id) ?? []).map((slip) => byHandSums(slip.facts.outside_run).excess).filter((amount) => amount > 0);
  // As `runs.rs` (T-0288 S2c): whom the run pays, fixed when it is sent.
  const figures = runSummaryOf(db, run, db.payslips.get(run.id) ?? []);
  const request = approvals
    ? submitMockRequest(
        approvals,
        requester ?? approvals.me,
        {
          request_type_code: RUN_TYPE,
          entity_ref: run.id,
          facts: asApiObject({
            month: run.month,
            legal_entity_name_ar: entity.name_ar,
            legal_entity_name_en: entity.name_en,
            employee_count: run.employee_count,
            gross_total: run.gross_total,
            deduction_total: run.deduction_total,
            net_total: run.net_total,
            left_out_people: figures.counts.left_out,
            paid_net_total: figures.in_run?.net ?? 0,
            ...unconfirmedFacts(db, run),
            ...(outside.length > 0 ? { outside_run_people: outside.length, outside_run_total: outside.reduce((sum, amount) => sum + amount, 0) } : {}),
            ...(over.length > 0 ? { outside_run_excess_people: over.length, outside_run_excess: over.reduce((sum, amount) => sum + amount, 0) } : {}),
          }),
        },
        approvals.now().toISOString(),
      )
    : null;
  Object.assign(run, { status: 'REVIEWED', reviewed_at: new Date().toISOString(), approval_request_id: request?.id ?? uuid('92000000', ++db.seq) });
}

/** Test helper: the approvals engine's decision (the worker applies it on the real server). */
export function approveRun(db: PayrollDb, runId: string) {
  const run = db.runs.find((candidate) => candidate.id === runId);
  if (run) Object.assign(run, { status: 'APPROVED', approved_at: new Date().toISOString() });
}

/** The free name as the server sends it: absent for a listed type, no null values. */
function freeName({ name_ar, name_en }: { name_ar?: string | null; name_en?: string | null }) {
  return name_ar ? { name_ar, ...(name_en ? { name_en } : {}) } : {};
}

/** The printed names of the codes in these payslips: a free name, the company's component, or our own list. */
function namesOf(db: PayrollDb, slips: readonly Payslip[]) {
  return (code: string) => {
    const free = slips.flatMap((slip) => slip.lines).find((line) => line.code === code && line.name_ar);
    if (free) return { code, name_ar: free.name_ar!, name_en: free.name_en ?? free.name_ar! };
    const component = db.components.find((candidate) => candidate.code === code);
    return component ? { code, name_ar: component.name_ar, name_en: component.name_en } : { code, ...printedName(code) };
  };
}

/** The name of a column that holds one part of an item (`part_name` in columns.rs). */
const partName = <N extends { name_ar: string; name_en: string }>(name: N, part: PayLine['column_part']): N =>
  part ? { ...name, name_ar: `${name.name_ar}: ${part === 'BASIC' ? 'الراتب الأساسي' : 'البدلات'}`, name_en: `${name.name_en}: ${part === 'BASIC' ? 'basic salary' : 'allowances'}` } : name;

/** `GET …/columns`: one column per code and kind, earnings first (the server also puts its own lines first). */
function runColumns(db: PayrollDb, slips: readonly Payslip[]): RunColumn[] {
  const nameOf = namesOf(db, slips);
  const columns = new Map<string, RunColumn>();
  for (const slip of slips) {
    const counted = new Set<string>();
    for (const line of slip.lines) {
      const key = itemKey(line);
      const column = columns.get(key) ?? { ...partName(nameOf(line.code), line.column_part), kind: line.kind, part: line.column_part ?? null, amount: 0, employee_count: 0 };
      columns.set(key, { ...column, amount: column.amount + line.amount, employee_count: column.employee_count + (counted.has(key) ? 0 : 1) });
      counted.add(key);
    }
  }
  const grouped = [...columns.values()].map((column): RunColumn => ({ ...column, group: groupOf(db, column) }));
  const order: RunColumnGroup[] = ['FIXED_PAY', 'ADDITION', 'DEDUCTION', 'EMPLOYER'];
  return grouped.sort((a, b) => order.indexOf(a.group!) - order.indexOf(b.group!));
}

/**
 * The server's group of an item (`payroll::columns::Groups`, T-0235): an earning of the contract or of a company
 * component is salary; every other earning is an addition.
 */
function groupOf(db: PayrollDb, item: Pick<RunColumn, 'code' | 'kind'> & Parted): RunColumnGroup {
  const { code, kind } = item;
  if (kind === 'DEDUCTION') return 'DEDUCTION';
  if (kind === 'EMPLOYER') return 'EMPLOYER';
  if (partOf(item)) return 'FIXED_PAY';
  return ['BASIC', 'HOUSING', 'OTHER', 'JOINER_DIFFERENCE_BASIC', 'JOINER_DIFFERENCE_ALLOWANCE', 'PAID_LEAVE_BASIC', 'PAID_LEAVE_ALLOWANCE', 'SALARY_CHANGE_BASIC', 'SALARY_CHANGE_ALLOWANCE'].includes(code) || db.components.some((component) => component.code === code) ? 'FIXED_PAY' : 'ADDITION';
}

/** The sums of the groups of one payslip, from its stored totals and its lines, as the server adds them. */
function groupTotals(db: PayrollDb, slip: Payslip): Required<RunGroupTotals> {
  const fixed = slip.lines
    .filter((line) => line.kind === 'EARNING' && groupOf(db, line) === 'FIXED_PAY')
    .reduce((sum, line) => sum + line.amount, 0);
  const basic = slip.lines.filter((line) => line.kind === 'EARNING' && !isAllowance(line)).reduce((sum, line) => sum + line.amount, 0);
  // Money lent and money that comes back are no cost (`RunGroupTotals::net_plus_employer`).
  const loans = (kind: PayLine['kind'], codes: readonly string[]) => slip.lines.filter((line) => line.kind === kind && codes.includes(line.code)).reduce((sum, line) => sum + line.amount, 0);
  const loan_payouts = loans('EARNING', ['LOAN_PAYOUT']);
  const loan_installments = loans('DEDUCTION', ['LOAN_INSTALLMENT', 'ADVANCE_RECOVERY']);
  return {
    fixed_pay: fixed,
    allowances: fixed - basic,
    cost: slip.net_amount + slip.employer_contribution - loan_payouts + loan_installments,
    loan_payouts,
    loan_installments,
    additions: slip.gross_amount - fixed,
    gross: slip.gross_amount,
    deductions: slip.deduction_amount,
    net: slip.net_amount,
    employer: slip.employer_contribution,
  };
}

const printedOvertime = { name_ar: 'العمل الإضافي', name_en: 'Overtime' };
/** Only what is to be paid; what was too much stands apart (s3m4-1). */
const outsideOf = (slip: Payslip) => byHandSums(slip.facts.outside_run).toPay;

/** `GET …/columns` as a whole: the columns, the run's sums by group and each payslip's, by employee code. */
export function runColumnsOf(db: PayrollDb, runId: string, slips: readonly Payslip[]) {
  const rows = [...slips].sort((a, b) => a.employee_code.localeCompare(b.employee_code)).map((slip) => ({ employee_id: slip.employee_id, totals: groupTotals(db, slip), outside_run: outsideOf(slip), outside_run_excess: byHandSums(slip.facts.outside_run).excess, note_count: noteCount(db, runId, slip.employee_id), loan_types: rowLoanTypes(slip) }));
  const totals = rows.reduce<Required<RunGroupTotals>>(
    (sum, { totals: row }) => ({
      fixed_pay: sum.fixed_pay + row.fixed_pay,
      allowances: sum.allowances + row.allowances,
      cost: sum.cost + row.cost,
      loan_payouts: sum.loan_payouts + row.loan_payouts,
      loan_installments: sum.loan_installments + row.loan_installments,
      additions: sum.additions + row.additions,
      gross: sum.gross + row.gross,
      deductions: sum.deductions + row.deductions,
      net: sum.net + row.net,
      employer: sum.employer + row.employer,
    }),
    { fixed_pay: 0, allowances: 0, cost: 0, loan_payouts: 0, loan_installments: 0, additions: 0, gross: 0, deductions: 0, net: 0, employer: 0 },
  );
  const columns = withLoanTypes(runColumns(db, slips), slips);
  const outside = new Map<string, Required<Schemas['RunOutsideItem']>>();
  for (const slip of slips) {
    const his = slip.facts.outside_run ?? [];
    for (const code of new Set(his.map((one) => one.code))) {
      const of = his.filter((one) => one.code === code);
      const { toPay, excess } = byHandSums(of);
      const item = outside.get(code) ?? { code, name_ar: of[0]!.name_ar, name_en: of[0]!.name_en, amount: 0, employee_count: 0, excess: 0, excess_employee_count: 0 };
      outside.set(code, { ...item, amount: item.amount + toPay, employee_count: item.employee_count + (toPay > 0 ? 1 : 0), excess: item.excess + excess, excess_employee_count: item.excess_employee_count + (excess > 0 ? 1 : 0) });
    }
  }
  const outside_run = [...outside.values()];
  const run = db.runs.find((one) => one.id === runId);
  const leftOut = new Set(run ? exclusionsOf(db, run, (slip) => rowFacts(db, slip)).groups.flatMap(({ people }) => people.map(({ employee }) => employee.employee_id)) : []);
  return {
    run_id: runId,
    columns,
    items_nobody_has: itemsNobodyHas(db, columns, outside_run),
    totals,
    rows,
    outside_run,
    outside_run_total: outside_run.reduce((sum, { amount }) => sum + amount, 0),
    outside_run_excess: outside_run.reduce((sum, { excess }) => sum + excess, 0),
    outside_run_left_out: rows.reduce((sum, row) => sum + (leftOut.has(row.employee_id) ? row.outside_run : 0), 0),
  };
}

const SUMMARY_METHODS: ReadonlyArray<Schemas['PaymentMethod']> = ['BANK_TRANSFER', 'NO_BANK_ACCOUNT'];

/**
 * `GET …/runs/{id}/summary` (T-0244 S1, `payroll::summary`): the run's columns and group totals as they are, the people
 * and net per payment method (every method, fixed order), and the latest LOCKED run of the same legal entity before
 * this month with the change. `left_out` = the run's exclusions (S7, `salaryHoldsMock`).
 */
export function runSummaryOf(db: PayrollDb, run: PayrollRun, all: readonly Payslip[], finds?: (slip: Payslip) => boolean): Schemas['RunSummary'] {
  const slips = finds ? all.filter(finds) : all;
  const { columns, totals, outside_run: outside_run_items, outside_run_total: outside_run, outside_run_excess, outside_run_left_out } = runColumnsOf(db, run.id, slips);
  const methodOf = (slip: Payslip) => rowFacts(db, slip).payment_method;
  const by_payment_method = SUMMARY_METHODS.map((method) => {
    const paid = slips.filter((slip) => methodOf(slip) === method);
    return { method, people: paid.length, net: paid.reduce((sum, slip) => sum + slip.net_amount, 0) };
  });
  const previousRun = db.runs
    .filter((other) => other.legal_entity_id === run.legal_entity_id && other.status === 'LOCKED' && other.month < run.month)
    .sort((a, b) => b.month.localeCompare(a.month))[0];
  const leftOutIds = new Set(exclusionsOf(db, run, (slip) => rowFacts(db, slip)).groups.flatMap(({ people }) => people.map(({ employee }) => employee.employee_id)));
  const counts = { included: slips.length, left_out: finds ? slips.filter((slip) => leftOutIds.has(slip.employee_id)).length : exclusionsOf(db, run, (slip) => rowFacts(db, slip)).total };
  // The people a run pays, and what they cost (T-0278).
  const paidOf = (one: PayrollRun, all: readonly Payslip[]) => {
    const out = new Set(exclusionsOf(db, one, (slip) => rowFacts(db, slip)).groups.flatMap(({ people }) => people.map(({ employee }) => employee.employee_id)));
    const in_run = runColumnsOf(db, one.id, all.filter((slip) => !out.has(slip.employee_id))).totals;
    return { in_run, net_plus_employer: in_run.cost };
  };
  const base = { run_id: run.id, month: run.month, status: run.status, breakdown_withheld: false, totals, outside_run, outside_run_excess, outside_run_items, outside_run_left_out, by_item: columns, by_payment_method, calculated_at: run.calculated_at, ...paidOf(run, slips) };
  if (!previousRun) return { ...base, counts, previous: null, change: null };
  const before = (db.payslips.get(previousRun.id) ?? []).filter((slip) => !finds || finds(slip));
  const then = runColumnsOf(db, previousRun.id, before).totals;
  const beforeOf = new Map(before.map((slip) => [slip.employee_id, slip]));
  const nowIds = new Set(slips.map((slip) => slip.employee_id));
  const linesKey = (slip: Payslip) =>
    slip.lines
      .map((line) => `${line.kind}:${line.code}:${line.amount}`)
      .sort()
      .join('|');
  const changed = slips.filter((slip) => {
    const old = beforeOf.get(slip.employee_id);
    return old !== undefined && (old.net_amount !== slip.net_amount || linesKey(old) !== linesKey(slip));
  }).length;
  return {
    ...base,
    counts,
    previous: { run_id: previousRun.id, month: previousRun.month, included: before.length, totals: then, ...paidOf(previousRun, before) },
    change: {
      gross: totals.gross - then.gross,
      deductions: totals.deductions - then.deductions,
      net: totals.net - then.net,
      included: slips.length - before.length,
      people_new: slips.filter((slip) => !beforeOf.has(slip.employee_id)).length,
      people_removed: before.filter((slip) => !nowIds.has(slip.employee_id)).length,
      people_changed: changed,
    },
  };
}

/** `GET /v1/payroll/entry-names`: the listed types, then the remembered names, of one kind. */
function suggest(db: PayrollDb, kind: 'ADDITION' | 'DEDUCTION', q: string, group = '') {
  const key = matchKey(q);
  const other = kind === 'ADDITION' ? 'DEDUCTION' : 'ADDITION';
  const keys = (item: EntryName) => [matchKey(item.name_ar), matchKey(item.name_en ?? '')];
  const rank = (item: EntryName) => (keys(item).includes(key) ? 0 : keys(item).some((k) => k.startsWith(key)) ? 1 : 2);
  const listed = ENTRY_TYPES[kind].filter((code) => !readyStopped(db, code) && !hasOwnInstead(db, code)).map((code): EntryName => ({ code, kind, ...printedName(code), listed: true }));
  const remembered = db.entryNames.filter((item) => item.kind === kind && !item.stopped_at).reverse();
  const ways = ({ code }: EntryName) => {
    const { ways: all, default: standard } = kind === 'ADDITION' ? waysOfItem(db, code, group) : START_WAYS;
    return { payment_way: all.length > 1 ? ('BOTH' as const) : standard, default_payment_way: standard };
  };
  return {
    items: [
      ...listed.filter((item) => keys(item).some((k) => k.includes(key))),
      ...remembered
        .filter((item) => keys(item).some((k) => k.includes(key)))
        .sort((a, b) => rank(a) - rank(b))
        .slice(0, 50),
    ].map((item) => ({ ...item, ...takenBySystem(kind, item.code, item.name_ar, item.name_en), ...ways(item) })),
    other_kind: !key ? null : (listedName(other, q) ?? db.entryNames.find((item) => item.kind === other && !item.stopped_at && matchKey(item.name_ar) === key) ?? null),
    overtime_ways: waysInput(overtimeWays(db.payItems, group)) as Required<Schemas['EntryWays']>,
  };
}

/** Remembers a name, or finds its spelling variant; a missing English name is filled in. */
function remember(db: PayrollDb, kind: EntryKind, name_ar: string, name_en: string | null): MockEntryName {
  const same = db.entryNames.find((item) => item.kind === kind && matchKey(item.name_ar) === matchKey(name_ar));
  // A joined name leads to the one that stayed.
  if (same?.joined_into) return db.entryNames.find((item) => item.code === same.joined_into)!;
  if (same) return Object.assign(same, { name_en: same.name_en ?? name_en });
  const created: MockEntryName = { code: `NAME_MOCK${++db.seq}`, kind, name_ar, name_en, listed: false };
  db.entryNames.push(created);
  return created;
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

function paged<T>(items: T[], url: URL, key: (item: T) => string) {
  const limit = Math.min(Number(url.searchParams.get('limit') ?? 50) || 50, 200);
  const cursor = url.searchParams.get('cursor');
  const start = cursor ? items.findIndex((item) => key(item) === cursor) + 1 : 0;
  const slice = items.slice(start, start + limit);
  const hasMore = start + limit < items.length;
  return { items: slice, page: { has_more: hasMore, next_cursor: hasMore ? key(slice[slice.length - 1]!) : null } };
}

/** Stores one entry, or says what is wrong with it. One call and a call for many go through here. */
function addEntry(db: PayrollDb, run: PayrollRun, input: RunEntryInput, keptCode?: string, keptWay?: EntryPaymentWay): { entry: RunEntry } | { problems: Array<{ field: string; code: string }>; status?: 409 } {
  // As the server (entry_names.rs `item_of`, T-0180): OVERTIME always; a code, or a name (never
  // both); without either the "other" type, which needs a note. A listed type's name is that type.
  const problems: Array<{ field: string; code: string }> = [];
  const unclear = reasonProblem(input.reason);
  if (unclear.length > 0) return { problems: unclear };
  if (input.payment_way === 'OUTSIDE_RUN' && (input.kind === 'DEDUCTION' || input.days != null)) return { problems: [{ field: 'payment_way', code: 'NOT_ALLOWED' }] };
  if (input.days != null) return addDays(db, run, input, input.days);
  const given = input.code?.trim() || null;
  const clean = (name: string | null | undefined) => name?.replace(/\s+/g, ' ').trim();
  const name = clean(input.name_ar);
  const english = clean(input.name_en) || null;
  const typed = !!name || !!english;
  let code = '';
  if (input.kind === 'OVERTIME') {
    if (typed) problems.push({ field: 'name_ar', code: 'NOT_ALLOWED' });
    code = 'OVERTIME';
  } else if (given) {
    if (typed) problems.push({ field: 'name_ar', code: 'NOT_ALLOWED' });
    else problems.push(...nameRefusal.code(input.kind, given));
    code = given;
  } else if (name === undefined && !english) code = OTHER_ENTRY_CODE[input.kind];
  else {
    code = listedName(input.kind, name ?? '')?.code ?? '';
    if (!code) problems.push(...nameRefusal.name('name_ar', name ?? '', input.kind), ...(english ? nameRefusal.name('name_en', english, input.kind) : []));
  }
  if (isOtherEntryCode(code) && !input.note?.trim()) problems.push({ field: 'note', code: 'REQUIRED' });
  if (readyStopped(db, code) && code !== keptCode) problems.push({ field: 'code', code: 'NAME_STOPPED' });
  if (problems.length > 0) return { problems };
  if (!paidIn(db, run).some((employee) => employee.id === input.employee_id)) {
    return { problems: [{ field: 'employee_id', code: 'NOT_IN_RUN' }] };
  }
  let free: MockEntryName | undefined;
  if (!code) {
    free = remember(db, input.kind, name!, english);
    if (free.stopped_at) return { problems: [{ field: 'name_ar', code: 'NAME_STOPPED' }] };
  } else if (code.startsWith('NAME_')) {
    free = db.entryNames.find((item) => item.kind === input.kind && item.code === code);
    if (!free) return { problems: [{ field: 'code', code: 'NOT_FOUND' }] };
    if (free.joined_into) free = db.entryNames.find((item) => item.code === free?.joined_into)!;
    // An entry that is corrected keeps its name, also a stopped one.
    if (free.stopped_at && code !== keptCode) return { problems: [{ field: 'code', code: 'NAME_STOPPED' }] };
  }
  // The ways of the item in the pay group of the run; an entry that keeps its item keeps its way (`entry_ways::way_of`).
  const ways = input.kind !== 'DEDUCTION' ? waysOfItem(db, free?.code ?? code, groupIdOfRun(db, run)) : START_WAYS;
  const payment_way = input.payment_way ?? keptWay ?? ways.default;
  if (payment_way !== keptWay && !ways.ways.includes(payment_way)) return { problems: [{ field: 'payment_way', code: 'PAYMENT_WAY_NOT_ALLOWED' }], status: 409 };
  const entry: RunEntry = {
    id: uuid('94000000', ++db.seq),
    run_id: run.id,
    employee_id: input.employee_id,
    kind: input.kind,
    payment_way,
    code: free?.code ?? code,
    ...(free ? freeName(free) : {}),
    amount: input.kind === 'OVERTIME' ? null : (input.amount ?? null),
    overtime_minutes: input.kind === 'OVERTIME' ? (input.overtime_minutes ?? null) : null,
    note: input.note ?? null,
    ...(input.consent_on ? { consent_on: input.consent_on } : {}),
    file_count: 0,
    version: 1,
    created_at: nowAfter(run.calculated_at),
  };
  db.entries.push(entry);
  entriesChanged(run);
  return { entry };
}

/** An entry in work days (T-0198d): a note, and no amount, code or name. */
function addDays(db: PayrollDb, run: PayrollRun, input: RunEntryInput, days: number): ReturnType<typeof addEntry> {
  const problems: Array<{ field: string; code: string }> = [];
  if (input.kind === 'OVERTIME') problems.push({ field: 'days', code: 'NOT_ALLOWED' });
  else if (!Number.isInteger(days) || days < 1 || days > 31) problems.push({ field: 'days', code: 'OUT_OF_RANGE' });
  for (const field of ['amount', 'code', 'name_ar'] as const) if (input[field] != null) problems.push({ field, code: 'NOT_ALLOWED' });
  if (!input.note?.trim()) problems.push({ field: 'note', code: 'REQUIRED' });
  if (!paidIn(db, run).some((employee) => employee.id === input.employee_id)) problems.push({ field: 'employee_id', code: 'NOT_IN_RUN' });
  if (problems.length > 0) return { problems };
  const entry: RunEntry = {
    id: uuid('94000000', ++db.seq),
    run_id: run.id,
    employee_id: input.employee_id,
    kind: input.kind,
    payment_way: 'IN_RUN',
    code: input.kind === 'ADDITION' ? 'WORK_DAYS_ADDED' : 'WORK_DAYS_DEDUCTED',
    amount: null,
    overtime_minutes: null,
    days,
    note: input.note ?? null,
    file_count: 0,
    version: 1,
    created_at: nowAfter(run.calculated_at),
  };
  db.entries.push(entry);
  entriesChanged(run);
  return { entry };
}

const refusedEntry = ({ problems, status }: { problems: Array<{ field: string; code: string }>; status?: 409 }) => error(status ?? 400, status ? 'CONFLICT' : 'VALIDATION_FAILED', problems);

/**
 * PATCH of one entry (T-0198 item 3): what is sent replaces what is stored, and the whole is checked as a
 * new entry. The same change again changes nothing.
 */
function changeEntry(db: PayrollDb, run: PayrollRun, entry: RunEntry, { expected_version, reason, ...change }: RunEntryUpdate) {
  const { employee_id, kind } = entry;
  const note = change.note === undefined ? entry.note : change.note?.trim() || null;
  const unclear = reasonProblem(reason);
  if (unclear.length > 0) return error(400, 'VALIDATION_FAILED', unclear);
  const days = change.days ?? (change.amount == null ? entry.days : null);
  const old = { ...entry };
  const before = run.needs_recalculation;
  const result = addEntry(
    db,
    run,
    days != null
      ? { employee_id, kind, days, note, ...(change.payment_way || entry.payment_way ? { payment_way: change.payment_way ?? entry.payment_way } : {}) }
      : {
          employee_id,
          kind,
          note,
          ...(change.payment_way || entry.payment_way ? { payment_way: change.payment_way ?? entry.payment_way } : {}),
          amount: change.amount ?? entry.amount,
          overtime_minutes: change.overtime_minutes ?? entry.overtime_minutes,
          ...(change.name_ar != null ? { name_ar: change.name_ar, name_en: change.name_en } : { code: change.code ?? (entry.days ? null : entry.code) }),
        },
    entry.code,
    (change.name_ar == null && (change.code ?? entry.code) === entry.code && !entry.days) ? (entry.payment_way ?? 'IN_RUN') : undefined,
  );
  if ('problems' in result) return refusedEntry(result);
  db.entries.pop();
  const content = ({ code, name_ar, name_en, amount, overtime_minutes, days: count, payment_way }: RunEntry) =>
    JSON.stringify([code, name_ar, name_en, amount, overtime_minutes, count, payment_way ?? 'IN_RUN']);
  const samePay = content(entry) === content(result.entry);
  // The consent belongs to the amount (T-0229).
  const consent_on = change.consent_on ?? (samePay ? entry.consent_on : undefined) ?? undefined;
  if (samePay) run.needs_recalculation = before;
  if (samePay && entry.note === result.entry.note && consent_on === entry.consent_on) return HttpResponse.json(shown(db, entry));
  if (entry.version !== expected_version) {
    run.needs_recalculation = before;
    return error(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
  }
  const { id, created_at } = entry;
  for (const field of ['name_ar', 'name_en', 'days', 'consent_on'] as const) delete entry[field];
  Object.assign(entry, result.entry, { ...(consent_on ? { consent_on } : {}), id, created_at, version: expected_version + 1 });
  noteEntry(db, old, entry, reason);
  return HttpResponse.json(shown(db, entry));
}

/** `employee_ids[n]` NOT_IN_RUN for every person outside `allowed`. */
function notAmong(ids: readonly string[], allowed: readonly string[]) {
  return ids.flatMap((id, n) => (allowed.includes(id) ? [] : [{ field: `employee_ids[${n}]`, code: 'NOT_IN_RUN' }]));
}

/** Some of the banks the server reads from a Saudi IBAN (T-0278 S12); one of them has no confirmed Arabic name. */
const BANKS: Record<string, [ar: string | null, en: string]> = { 80: ['مصرف الراجحي', 'Al Rajhi Bank'], 20: ['بنك الرياض', 'Riyad Bank'], 95: [null, 'Emirates NBD'] };
const bankOfIban = (iban: string | null | undefined) => {
  const [bank_name_ar, bank_name_en] = BANKS[iban?.slice(4, 6) ?? ''] ?? [null, null];
  return { bank_name_ar, bank_name_en };
};

/** `employees[]` of the payslip list: what is recorded today (T-0198 item 5). */
const HEAD_OFFICE = '5b000000-0000-4000-8000-000000000001';

/** `bank` of a person (`with_bank`): without the number. */
function bankFact(db: PayrollDb, id: string): PayslipEmployee['bank'] {
  const employee = db.people.employees.find((one) => one.id === id);
  const bank = bankOfIban(storedDetails(db.people, id).salary_destination === 'BANK_ACCOUNT_KSA' ? employee?.iban : null);
  return bank.bank_name_en ? { code: bankCode(employee!.iban!), name_ar: bank.bank_name_ar ?? null, name_en: bank.bank_name_en } : null;
}
const bankCode = (iban: string) => iban.slice(4, 6);

/** The people a filter of the summary finds: every named fact, each by one of its values. */
function foundBy(db: PayrollDb, query: URLSearchParams): (slip: Payslip) => boolean {
  const wanted = (name: string) => query.get(name)?.split(',') ?? null;
  return (slip) => {
    const facts = rowFacts(db, slip);
    const own = { department_id: facts.org_unit_id, location_id: facts.work_location_id, job_title_id: facts.job_title_id, nationality: facts.nationality, payment: facts.salary_destination === 'CASH' ? 'CASH' : facts.payment_method, employment_kind: facts.employment_kind };
    return Object.entries(own).every(([name, value]) => wanted(name)?.some((one) => one === (value ?? 'NONE') || (one === 'NON_SAUDI' && !!value && value !== 'SAU')) ?? true);
  };
}

function rowFacts(db: PayrollDb, slip: Payslip, withIdentity = false): PayslipEmployee {
  const employee = db.people.employees.find((candidate) => candidate.id === slip.employee_id);
  const unit = db.people.orgUnits.find((candidate) => candidate.id === employee?.org_unit_id);
  const position = db.people.positions.find((candidate) => candidate.id === employee?.position_id);
  const business = db.people.catalogues.units.find((candidate) => candidate.id === employee?.business_unit_id);
  const details = storedDetails(db.people, slip.employee_id);
  const account = { BANK_ACCOUNT_KSA: employee?.iban, PAYROLL_CARD: details.payroll_card_number, FOREIGN_BANK_ACCOUNT: details.foreign_account, CASH: null }[details.salary_destination];
  const idNumber = employee?.national_id ?? employee?.iqama_number;
  return {
    employee_id: slip.employee_id,
    employee_code: slip.employee_code,
    full_name_ar: employee?.full_name_ar,
    full_name_en: employee?.full_name_en,
    org_unit_id: unit?.id ?? null,
    job_title_id: position?.id ?? null,
    work_location_id: HEAD_OFFICE,
    org_unit_name_ar: unit?.name_ar ?? null,
    org_unit_name_en: unit?.name_en ?? null,
    job_title_ar: position?.title_ar ?? null,
    job_title_en: position?.title_en ?? null,
    nationality: employee?.nationality ?? 'SAU',
    payment_method: ['CASH', 'MISSING_ACCOUNT'].includes(paidTo(db, slip.employee_id)) ? 'NO_BANK_ACCOUNT' : 'BANK_TRANSFER',
    salary_destination: paidTo(db, slip.employee_id),
    hire_date: employee?.hire_date,
    work_location_name_ar: 'المكتب الرئيسي',
    work_location_name_en: 'Head office',
    employment_kind: contractOf(db, slip.employee_id)?.employment_kind ?? 'FULL_TIME',
    business_unit_name_ar: business?.name_ar ?? null,
    business_unit_name_en: business?.name_en ?? null,
    // Only the payslip list fills them in.
    end_date: null,
    moved_from_group: null,
    ...(!withIdentity || db.hidesIdentity
      ? {}
      : db.damagedIdentity?.has(slip.employee_id)
        ? { identity_unreadable: true }
        : {
            identity: {
              id_number_masked: idNumber ? mask(idNumber) : null,
              account_masked: account ? mask(account) : null,
              bank_name: details.salary_destination === 'FOREIGN_BANK_ACCOUNT' ? (details.foreign_bank_name ?? details.foreign_bank_bic) : null,
              ...bankOfIban(details.salary_destination === 'BANK_ACCOUNT_KSA' ? employee?.iban : null),
            },
          }),
  };
}

export function createPayrollHandlers(db: PayrollDb): RequestHandler[] {
  const findRun = (id: string) => {
    const run = db.runs.find((candidate) => candidate.id === id);
    if (run) markOutdated(db, run);
    return run;
  };
  const editable = (run: PayrollRun) => run.status === 'DRAFT' || run.status === 'CALCULATED';
  const notOpen = () => error(409, 'CONFLICT', [{ field: 'status', code: 'RUN_NOT_OPEN' }]);
  /** Why a run is not deleted: closed, or sent before. */
  const kept = (run: PayrollRun) =>
    !editable(run) ? notOpen() : run.reviewed_at || run.approval_request_id ? error(409, 'CONFLICT', [{ field: 'status', code: 'WAS_SENT' }]) : null;

  return [
    ...runNotesHandlers(db),
    // First: trial runs refuse before the general routes answer (T-0244 S9).
    ...createTrialHandlers(db, (legalEntityId, month) => newRun(db, legalEntityId, month)),
    ...createPayGroupHandlers(db, (legalEntityId, month) => newRun(db, legalEntityId, month)),
    ...createCalcSettingsHandlers(db, (payGroupId) => {
      // Every legal entity has its default group before anything asks for it.
      for (const entity of MOCK_LEGAL_ENTITIES) defaultGroupOf(db, entity.id);
      return payGroupsOf(db).groups.some((group) => group.id === payGroupId);
    }),
    ...createCorrectionHandlers(db, calculate),
    ...createLateJoinerHandlers(db),
    ...createEntryFileHandlers(db, { paidIn, addEntry }),
    ...createPayrollMonthHandlers(db),
    ...runAttendanceHandlers(db),
    ...lawHandlers(db),
    ...createReopenHandlers(db),
    ...entryHistoryHandlers(db),
    ...createSkipHandlers(db),
    ...createSalaryChangeHandlers(db),
    ...createSalaryHoldHandlers(db, { facts: (slip) => rowFacts(db, slip) }),
    http.get('*/v1/payroll/employees/:employeeId/pay', ({ params }) => {
      const id = String(params.employeeId);
      if (!db.people.employees.some((employee) => employee.id === id)) return error(404, 'NOT_FOUND');
      const contract = contractOf(db, id);
      const components = componentsIn(db, id, db.today, db.today);
      const body: EmployeePay = {
        employee_id: id,
        contract: contract
          ? {
              contract_id: contract.id,
              basic_salary: contract.basic_salary,
              housing_allowance: contract.housing_allowance,
              other_allowances: contract.other_allowances,
              weekly_hours: contract.weekly_hours,
            }
          : null,
        components: db.components.filter((component) => component.employee_id === id),
        monthly_total:
          (contract ? contract.basic_salary + contract.housing_allowance + contract.other_allowances : 0) +
          components.reduce((sum, component) => sum + component.amount, 0),
      };
      return HttpResponse.json(body);
    }),
    http.get('*/v1/payroll/employees/:employeeId/pay-history', ({ params, request }) => {
      const id = String(params.employeeId);
      if (!db.people.employees.some((employee) => employee.id === id)) return error(404, 'NOT_FOUND');
      const year = new URL(request.url).searchParams.get('year');
      return HttpResponse.json(payHistory(db, id, year ? Number(year) : null));
    }),
    http.post('*/v1/payroll/employees/:employeeId/pay', async ({ params, request }) => {
      const input = (await request.json()) as PayComponentInput;
      const id = String(params.employeeId);
      // As `components.rs`: the same name has the same code and English name in the whole company.
      const same = allowanceNamed(db, input.name_ar);
      // A code is given by the server; a sent one is an allowance the company has.
      if (input.code && !hasAllowanceCode(db, input.code)) return error(400, 'VALIDATION_FAILED', [{ field: 'code', code: 'UNKNOWN_CODE' }]);
      const code = input.code ?? same?.code ?? `PAY_${String(++db.seq).padStart(16, '0')}`;
      if (allowanceStopped(db, code)) return error(400, 'VALIDATION_FAILED', [{ field: input.code ? 'code' : 'name_ar', code: 'NAME_STOPPED' }]);
      if (db.components.some((component) => component.employee_id === id && component.code === code && !component.effective_to)) {
        return error(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
      }
      const created: PayComponent = { id: uuid('91000000', 5000 + ++db.seq), employee_id: id, ...input, code, name_en: input.name_en ?? same?.name_en ?? input.name_ar, effective_to: input.effective_to ?? null, created_at: T0 };
      db.components.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.delete('*/v1/payroll/pay-components/:componentId', ({ params }) => {
      const index = db.components.findIndex((component) => component.id === params.componentId);
      if (index < 0) return error(404, 'NOT_FOUND');
      db.components.splice(index, 1);
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/payroll/runs', ({ request }) => {
      const url = new URL(request.url);
      const entity = url.searchParams.get('legal_entity_id');
      const status = url.searchParams.get('status');
      const group = url.searchParams.get('pay_group_id');
      const month = url.searchParams.get('month');
      const items = db.runs
        .filter((run) => (!month || run.month === month) && (!entity || run.legal_entity_id === entity) && (!status || run.status === status) && (!group || groupIdOfRun(db, run) === group))
        .sort((a, b) => b.month.localeCompare(a.month));
      return HttpResponse.json(paged(items, url, (run) => run.id));
    }),
    http.post('*/v1/payroll/runs', async ({ request }) => {
      const input = (await request.json()) as PayrollRunInput;
      // One run per (legal entity, pay group, month): this route makes the default group's run.
      const group = defaultGroupOf(db, input.legal_entity_id).id;
      if (db.runs.some((run) => groupIdOfRun(db, run) === group && run.month === input.month)) {
        return error(409, 'CONFLICT', [{ field: 'month', code: 'DUPLICATE' }]);
      }
      const unrun = refuseAfterUnrunMonth(db, group, input.month);
      if (unrun) return unrun;
      const run = newRun(db, input.legal_entity_id, input.month);
      db.runs.push(run);
      return HttpResponse.json(run, { status: 201 });
    }),
    http.get('*/v1/payroll/runs/:runId', ({ params }) => {
      const run = findRun(String(params.runId));
      return run ? HttpResponse.json(run) : error(404, 'NOT_FOUND');
    }),
    http.get('*/v1/payroll/runs/:runId/deletion', ({ params }) => {
      const run = findRun(String(params.runId));
      return run ? (kept(run) ?? HttpResponse.json(deletionOf(db, run))) : error(404, 'NOT_FOUND');
    }),
    http.delete('*/v1/payroll/runs/:runId', ({ params }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const refused = kept(run);
      if (refused) return refused;
      for (const later of deletionOf(db, run).later_runs) {
        const touched = findRun(later.run_id);
        if (touched?.status === 'CALCULATED') touched.needs_recalculation = true;
      }
      const mine = new Set(db.entries.filter((entry) => entry.run_id === run.id).map(({ id }) => id));
      for (const { record } of db.files?.files ?? []) if (record.owner_id && mine.has(record.owner_id)) record.status = 'REMOVED';
      db.entries = db.entries.filter((entry) => !mine.has(entry.id));
      db.payslips.delete(run.id);
      db.held?.delete(run.id);
      db.loans?.free(run.id);
      db.runs.splice(db.runs.indexOf(run), 1);
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/payroll/runs/:runId/entries', ({ params }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const items = db.entries.filter((entry) => entry.run_id === params.runId).map((entry) => shown(db, entry));
      return HttpResponse.json({ items, legal_warnings: editable(run) ? legalWarnings(db, items) : [] });
    }),
    http.post('*/v1/payroll/runs/:runId/entries', async ({ params, request }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const input = (await request.json()) as RunEntryInput;
      // As the server: a repeat answers with the stored entry, also when the run has closed since.
      const key = input.idempotency_key ?? null;
      const sent = JSON.stringify([run.id, { ...input, name_en: null }]);
      const stored = key ? db.entryKeys.get(key) : undefined;
      if (stored) {
        // Other content, or the entry was deleted since (q412-1).
        if (stored.sent !== sent || !db.entries.includes(stored.entry)) return error(409, 'CONFLICT', [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
        return HttpResponse.json(stored.entry, { status: 201 });
      }
      if (!editable(run)) return notOpen();
      const result = addEntry(db, run, input);
      if ('problems' in result) return refusedEntry(result);
      noteEntry(db, null, result.entry, input.reason);
      if (key) db.entryKeys.set(key, { entry: result.entry, sent });
      return HttpResponse.json(result.entry, { status: 201 });
    }),
    http.patch('*/v1/payroll/runs/:runId/entries/:entryId', async ({ params, request }) => {
      const run = findRun(String(params.runId));
      const entry = db.entries.find((candidate) => candidate.id === params.entryId);
      if (!run || !entry) return error(404, 'NOT_FOUND');
      if (!editable(run)) return notOpen();
      return changeEntry(db, run, entry, (await request.json()) as RunEntryUpdate);
    }),
    http.delete('*/v1/payroll/runs/:runId/entries/:entryId', async ({ params, request }) => {
      const sent = new URL(request.url).searchParams.get('expected_version');
      if (sent === null) return error(400, 'VALIDATION_FAILED', [{ field: 'expected_version', code: 'REQUIRED' }]);
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (!editable(run)) return notOpen();
      const index = db.entries.findIndex((entry) => entry.id === params.entryId);
      if (index < 0) return error(404, 'NOT_FOUND');
      const text = await request.text();
      const { reason } = (text ? JSON.parse(text) : {}) as { reason?: string };
      const unclear = reasonProblem(reason);
      if (unclear.length > 0) return error(400, 'VALIDATION_FAILED', unclear);
      // As the server (q552-2): only the version that was read is deleted.
      if ((db.entries[index]!.version ?? 0) !== Number(sent)) return error(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      for (const { record } of db.files?.files ?? []) if (record.owner_id === params.entryId) record.status = 'REMOVED';
      noteEntry(db, db.entries[index]!, null, reason);
      db.entries.splice(index, 1);
      entriesChanged(run);
      return new HttpResponse(null, { status: 204 });
    }),
    http.post('*/v1/payroll/runs/:runId/calculate', ({ params, request: asked }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      // T-0185: a run still REVIEWED although its request was returned opens again by calculating.
      const request = db.approvals?.requests.find((candidate) => candidate.id === run.approval_request_id);
      if (!editable(run) && !(run.status === 'REVIEWED' && request?.status === 'RETURNED')) return notOpen();
      const others = acceptUnconfirmed(db, run, new URL(asked.url).searchParams.get('accept_unconfirmed'), () => calculate(db, run));
      if (others) return error(409, 'CONFLICT', others);
      return HttpResponse.json(run);
    }),
    http.post('*/v1/payroll/runs/:runId/review', ({ params, request }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status !== 'CALCULATED') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CALCULATED' }]);
      const sheet = attendanceRefusal(db, run, new URL(request.url).searchParams.get('accept_unconfirmed'));
      if (sheet) return error(409, 'CONFLICT', sheet);
      if (mustRecalculate(run)) return error(409, 'CONFLICT', [{ field: 'run', code: 'ENTRIES_CHANGED' }]);
      const stopped = sendingStops(db, run);
      if (stopped.length > 0) {
        return error(409, 'CONFLICT', [{ field: 'run', code: 'SENDING_STOPPED' }, ...stopped.map((stop) => ({ field: `employee:${stop.employee.employee_code}`, code: stop.code }))]);
      }
      const twice = paidTwice(db, run, new URL(request.url).searchParams.get('accept_repeats'));
      if (twice) return error(409, 'CONFLICT', twice);
      const changed = inputsChanged(db, run);
      if (changed.length > 0) {
        Object.assign(run, { needs_recalculation: true, recalculation: 'NEEDED' } satisfies Partial<PayrollRun>);
        return error(409, 'CONFLICT', [{ field: 'run', code: 'INPUTS_CHANGED' }, ...changed]);
      }
      sendRun(db, run);
      return HttpResponse.json(run);
    }),
    http.post('*/v1/payroll/runs/:runId/lock', ({ params }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status !== 'APPROVED') return error(409, 'CONFLICT');
      if (sheetMoved(db, run)) {
        Object.assign(run, { status: 'CALCULATED', approved_at: null, needs_recalculation: true });
        return error(409, 'CONFLICT', [{ field: 'run', code: 'ATTENDANCE_CHANGED' }]);
      }
      if (lockOverHalf(db, run)) {
        Object.assign(run, { status: 'CALCULATED', approved_at: null });
        return error(409, 'CONFLICT', [{ field: 'run', code: 'DEDUCTIONS_OVER_HALF' }]);
      }
      const changed = inputsChanged(db, run);
      if (changed.length > 0) {
        Object.assign(run, { status: 'CALCULATED', approved_at: null, needs_recalculation: true });
        return error(409, 'CONFLICT', [{ field: 'run', code: 'INPUTS_CHANGED' }, ...changed]);
      }
      Object.assign(run, { status: 'LOCKED', locked_at: new Date().toISOString() });
      writeDatesAtLock(db, run);
      trackRun(db, run);
      db.loans?.deduct(run);
      return HttpResponse.json(run);
    }),
    ...companyNameHandlers(db),
    ...payItemHandlers(db),
    ...ticketPolicyHandlers(db.tickets, () => db.people.employees),
    ...tripPolicyHandlers(db.trips, () => tripPeople(db.people)),
    ...hourPolicyHandlers(db.hours, () => tripPeople(db.people)),
    ...insurancePeopleHandlers(db.people, db.insurance, { month: db.today.slice(0, 7), contractOf: (id) => contractOf(db, id), groupOf: (id) => groupOfEmployee(db, id, db.people.employees.find((one) => one.id === id)?.legal_entity_id ?? '', db.today.slice(0, 7)) }),
    http.get('*/v1/payroll/entry-names', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const kind = query.get('kind');
      if (kind !== 'ADDITION' && kind !== 'DEDUCTION') return error(400, 'VALIDATION_FAILED', [{ field: 'kind', code: 'NOT_ALLOWED' }]);
      const q = query.get('q') ?? '';
      if ([...q.trim()].length > 60) return error(400, 'VALIDATION_FAILED', [{ field: 'q', code: 'TOO_LONG' }]);
      return HttpResponse.json(suggest(db, kind, q, query.get('pay_group_id') ?? ''));
    }),
    http.get('*/v1/payroll/runs/:runId/columns', ({ params }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      return HttpResponse.json({ ...runColumnsOf(db, run.id, db.payslips.get(run.id) ?? []), calculated_at: run.calculated_at });
    }),
    http.get('*/v1/payroll/runs/:runId/summary', ({ params, request }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const slips = db.payslips.get(run.id);
      if (!run.calculated_at || !slips) return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CALCULATED' }]);
      // Withheld like `by_payment_method` (T-0244 S8): only a payroll reader is answered here, so always sent.
      const finds = foundBy(db, new URL(request.url).searchParams);
      return HttpResponse.json({ ...runSummaryOf(db, run, slips, finds), ...peopleShares(db, run, slips.filter(finds)) });
    }),
    http.get('*/v1/payroll/runs/:runId/payslips', ({ params, request }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const url = new URL(request.url);
      const only = url.searchParams.get('employee_id');
      const page = paged((db.payslips.get(run.id) ?? []).filter((slip) => !only || slip.employee_id === only), url, (slip) => slip.employee_code);
      const { id, name_ar, name_en } = MOCK_LEGAL_ENTITIES.find((entity) => entity.id === run.legal_entity_id)!;
      return HttpResponse.json({
        ...page,
        employees: page.items.map((slip) => ({ ...rowFacts(db, slip, url.searchParams.get('with_identity') === 'true'), ...(url.searchParams.get('with_bank') === 'true' && !db.hidesIdentity ? { bank: bankFact(db, slip.employee_id) } : {}), end_date: db.people.employees.find(({ id }) => id === slip.employee_id)?.end_date ?? null, moved_from_group: db.movedFrom?.get(slip.employee_id) ?? null })),
        establishment: { legal_entity_id: id, name_ar, name_en, gosi_registration_no: '900000001' },
      });
    }),
    http.post(/\/v1\/payroll\/runs\/(?<runId>[^/]+)\/table\/(?<kind>xlsx|pdf)$/, async ({ params, request }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const slips = db.payslips.get(run.id) ?? [];
      const { calculated_at, employee_ids, columns } = (await request.json()) as RunTableInput;
      if (!run.calculated_at) return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CALCULATED' }]);
      if (calculated_at !== run.calculated_at) return error(409, 'CONFLICT', [{ field: 'calculated_at', code: 'STALE' }]);
      if (employee_ids.length === 0 || employee_ids.length > 2000) return error(400, 'VALIDATION_FAILED', [{ field: 'employee_ids', code: 'OUT_OF_RANGE' }]);
      const items = new Set(slips.flatMap((slip) => slip.lines.map(({ kind, code }) => `${kind}:${code}`)));
      const refused = [
        ...notAmong(employee_ids, slips.map((slip) => slip.employee_id)),
        ...columns.flatMap(({ column, kind, code }, n) => (column === 'ITEM' && !items.has(`${kind}:${code}`) ? [{ field: `columns[${n}]`, code: 'NOT_IN_RUN' }] : [])),
      ];
      if (refused.length > 0) return error(400, 'VALIDATION_FAILED', refused);
      if (params.kind === 'pdf') {
        // As many cells as one PDF takes.
        if (employee_ids.length * columns.length > 40_000) return error(400, 'VALIDATION_FAILED', [{ field: 'columns', code: 'TOO_MANY_TO_PRINT' }]);
        return new HttpResponse(new Blob(['%PDF-mock'], { type: 'application/pdf' }), { headers: { 'Content-Type': 'application/pdf' } });
      }
      const type = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
      return new HttpResponse(new Blob(['PK-mock'], { type }), { headers: { 'Content-Type': type } });
    }),
    http.post('*/v1/payroll/runs/:runId/payslips/pdf', async ({ params, request }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const slips = db.payslips.get(run.id);
      if (!slips) return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CALCULATED' }]);
      const ids = ((await request.json()) as { employee_ids?: string[] | null }).employee_ids ?? null;
      if (ids?.length === 0) return error(400, 'VALIDATION_FAILED', [{ field: 'employee_ids', code: 'REQUIRED' }]);
      if ((ids ?? slips).length > 200) return error(400, 'VALIDATION_FAILED', [{ field: 'employee_ids', code: 'TOO_MANY' }]);
      const refused = notAmong(ids ?? [], slips.map((slip) => slip.employee_id));
      if (refused.length > 0) return error(400, 'VALIDATION_FAILED', refused);
      return new HttpResponse(new Blob(['%PDF-mock'], { type: 'application/pdf' }), { headers: { 'Content-Type': 'application/pdf' } });
    }),
    http.post('*/v1/payroll/runs/:runId/entries/bulk', async ({ params, request }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const { employee_ids, idempotency_key, ...item } = (await request.json()) as RunEntriesInput;
      if (employee_ids.length === 0) return error(400, 'VALIDATION_FAILED', [{ field: 'employee_ids', code: 'REQUIRED' }]);
      if (employee_ids.length > 500) return error(400, 'VALIDATION_FAILED', [{ field: 'employee_ids', code: 'TOO_MANY' }]);
      const ids = [...new Set(employee_ids)].sort();
      const sent = JSON.stringify([run.id, ids, { ...item, name_en: null }]);
      const stored = idempotency_key ? db.bulkKeys.get(idempotency_key) : undefined;
      if (stored) {
        if (stored.sent !== sent || !stored.entries.every((entry) => db.entries.includes(entry))) {
          return error(409, 'CONFLICT', [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
        }
        return HttpResponse.json({ items: stored.entries }, { status: 201 });
      }
      if (!editable(run)) return notOpen();
      const refused = notAmong(employee_ids, paidIn(db, run).map((employee) => employee.id));
      if (refused.length > 0) return error(400, 'VALIDATION_FAILED', refused);
      const added: RunEntry[] = [];
      for (const employee_id of ids) {
        const result = addEntry(db, run, { ...item, payment_way: item.payment_way ?? undefined, employee_id });
        // The item is the same for everybody, so the first refusal is everybody's.
        if ('problems' in result) return refusedEntry(result);
        added.push(result.entry);
      }
      for (const entry of added) noteEntry(db, null, entry, item.reason);
      if (idempotency_key) db.bulkKeys.set(idempotency_key, { entries: added, sent });
      return HttpResponse.json({ items: added }, { status: 201 });
    }),
    http.get('*/v1/payroll/runs/:runId/payslips/:employeeId', ({ params }) => {
      const slip = (db.payslips.get(String(params.runId)) ?? []).find((candidate) => candidate.employee_id === params.employeeId);
      if (!slip) return error(404, 'NOT_FOUND');
      // Only ONE payslip carries the company's component names (the list leaves them empty).
      const names = new Map(
        db.components
          .filter((component) => component.employee_id === slip.employee_id && slip.lines.some((line) => line.code === component.code))
          .map(({ code, name_ar, name_en }) => [code, { code, name_ar, name_en }]),
      );
      for (const { code, name_ar, name_en } of slip.lines) {
        if (name_ar) names.set(code, { code, name_ar, name_en: name_en ?? name_ar });
      }
      const run = findRun(String(params.runId))!;
      const salary_changes = slip.facts.salary_changes?.map((change) => ({ ...change, recorded: db.salaryRecords?.(slip.employee_id, change) ?? [] }));
      return HttpResponse.json({ ...slip, facts: { ...slip.facts, ...(salary_changes ? { salary_changes } : {}) }, component_names: [...names.values()], payment: paymentOfSlip(db, run, slip) });
    }),
    http.get('*/v1/payroll/runs/:runId/payslips/:employeeId/pdf', ({ params }) => {
      const slip = (db.payslips.get(String(params.runId)) ?? []).some((candidate) => candidate.employee_id === params.employeeId);
      if (!slip) return error(404, 'NOT_FOUND');
      return new HttpResponse(new Blob(['%PDF-mock'], { type: 'application/pdf' }), { headers: { 'Content-Type': 'application/pdf' } });
    }),
    http.get('*/v1/payroll/runs/:runId/comparison', ({ params }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      const previousMonth = shiftMonth(run.month, -1);
      const previous = db.runs.find((candidate) => candidate.legal_entity_id === run.legal_entity_id && candidate.month === previousMonth);
      const now = db.payslips.get(run.id) ?? [];
      const before = previous ? (db.payslips.get(previous.id) ?? []) : [];
      const ids = new Set([...now, ...before].map((slip) => slip.employee_id));
      const items: ComparisonItem[] = [...ids].map((id) => {
        const a = before.find((slip) => slip.employee_id === id);
        const b = now.find((slip) => slip.employee_id === id);
        // As `changed_codes` in payslips.rs.
        const codes = (slip?: Payslip) => {
          const sums = new Map<string, number>();
          for (const line of slip?.lines ?? []) sums.set(comparedCode(line), (sums.get(comparedCode(line)) ?? 0) + line.amount);
          return sums;
        };
        const [ca, cb] = [codes(a), codes(b)];
        const changed = [...new Set([...ca.keys(), ...cb.keys()])].filter((code) => ca.get(code) !== cb.get(code)).sort();
        return {
          employee_id: id,
          employee_code: (b ?? a)!.employee_code,
          change: !a ? 'NEW' : !b ? 'REMOVED' : changed.length > 0 ? 'CHANGED' : 'SAME',
          previous_net: a?.net_amount ?? null,
          current_net: b?.net_amount ?? null,
          net_difference: (b?.net_amount ?? 0) - (a?.net_amount ?? 0),
          previous_gross: a?.gross_amount ?? null,
          current_gross: b?.gross_amount ?? null,
          changed_codes: changed,
        };
      });
      const sum = (slips: Payslip[]) => slips.reduce((total, slip) => total + slip.net_amount, 0);
      return HttpResponse.json({
        run_id: run.id,
        previous_run_id: previous?.id ?? null,
        previous_month: previousMonth,
        previous_net_total: sum(before),
        current_net_total: sum(now),
        net_difference: sum(now) - sum(before),
        items,
        names: [...new Set(items.flatMap((item) => item.changed_codes))].sort().map(namesOf(db, [...now, ...before])),
      });
    }),
    ...paymentHandlers(db, rowFacts),
    ...transferHandlers(db, rowFacts),
    ...outsidePaymentHandlers(db, rowFacts),
    // The bank file (WPS) and the Mudad pre-check (T-0244 S9a): `payrollExportMock`.
    ...createPayrollExportHandlers(db, {
      findRun,
      paid: (run, slip) => paymentOfSlip(db, run, slip)?.status === 'HANDED_OVER',
      later: (run, slip) => {
        const carried = paymentOfSlip(db, run, slip)?.carried;
        return !!carried && db.runs.find((one) => one.id === carried.run_id)?.status !== 'LOCKED';
      },
      // As `wps.rs`: the export is stamped on the run (a reopening after it asks for `acknowledge_bank_file`).
      stamp: (run) => {
        run.wps_exported_at = nowAfter(run.reopened_at);
      },
    }),
  ];
}
