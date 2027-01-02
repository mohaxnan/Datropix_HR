import type { SettlementDifferenceInput } from '@/modules/eos/differences/differencesModel';
import type { SalaryMonth, SalaryMonthInput } from '@/modules/eos/salary/salaryModel';
import { type MockDifference, chooseDifference, differencesIn } from './settlementDifferencesMock';
import { decideSalary, salaryIn } from './settlementSalaryMock';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { calculateSettlement } from '@/modules/eos/eosModel';
import {
  ALL_TERMINATION_TYPES,
  type CustodyCharge,
  type CustodyItem,
  type EarlierMonthAnswerInput,
  type RecalculateInput,
  type Settlement,
  type SettlementCustodyInput,
  type SettlementDocument,
  type SettlementExit,
  type SettlementExitLinesInput,
  type SettlementInput,
  type SettlementPaymentInput,
  type SettlementPaymentReversalInput,
  type EntryKind,
  type SettlementAmountChange,
  type SettlementAmountInput,
  type SettlementEntry,
  type SettlementEntryInput,
  type SettlementEntryUpdate,
  type SettlementRequestInput,
  type SettlementRemark,
  type SettlementRemarkInput,
  type SettlementRemarkUpdate,
  type SettlementWagePart,
} from '@/modules/eos/eosTypes';
import type { CustodyDb } from './custodyHandlers';
import { MOCK_LEGAL_ENTITIES, type PeopleDb } from './peopleData';
import { matching } from './peopleHandlers';
import { loanActor } from './loanMonths';
import { type LoansDb, createLoansDb, outstandingFor } from './loansHandlers';
import { leaves, onUnpaidPayslip } from './loansRules';
import { MOCK_ME } from './approvalsHandlers';
import { type FilesDb, fileCounts } from './filesHandlers';
import { ENTRY_TYPES } from '@/modules/payroll/payrollModel';
import { type OpenLeave, holdsBalance } from '@/modules/eos/leaves/openLeavesModel';
import { type MockMonths, answerMonth, monthsOf, monthsStop, releaseMonths } from './earlierMonthsMock';
import { printedName } from './entryNames';
import { type MockSheet, createSettlementSheetHandlers, sheetOf, sheetStops, sheetWarnings } from './settlementSheetMock';

/**
 * MSW handlers for `/v1/eos/*` (paths and shapes of the T-0122 backend `routes/eos.rs` +
 * `crates/eos/src/settlements.rs`): settlements DRAFT → PENDING_APPROVAL → CONFIRMED (or CANCELLED),
 * recalculate (optionally new terms), the document data. Numbers from `calculateSettlement` (the
 * backend's default rules); wage = latest contract, leave = a synthetic balance, loans = the loans
 * mock. `decideSettlement` stands in for the approvals engine. Custody (T-0125): the OPEN assignments
 * of the custody mock are the un-returned items; PUT …/custody charges / waives them, submit refuses
 * with 409 CUSTODY_OUTSTANDING, the decision sends the settlement back to DRAFT with CUSTODY_CHANGED
 * when the items differ from those frozen at submit. The two refusals of a settlement made by an exit case (T-0152 S2
 * server) have no data of their own here: a test names the settlement in `fromExitCase` (recalculate with other
 * terms → 409 TERMS_FROM_EXIT_CASE on the changed field) or `outdatedConfirmation` (submit → 409 `exit_lines`
 * CONFIRMATION_OUTDATED until it is recalculated). `exits` gives a settlement the facts of its exit case: the notice
 * lines and the Art. 77 compensation follow, PUT …/exit-lines confirms them, and a confirmation holds only for the
 * amounts it was given for. `pay` gives an employee what he has beyond the amounts of his contract (T-0280 S4a): monthly
 * allowances, and under the code HOUSING what its formula gives. Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

/** What the mock knows of an exit case; `compensation` = the Art. 77 line (amount, basis code, days). */
export interface MockExit {
  initiated_by: SettlementExit['initiated_by'];
  notice_owed_by: SettlementExit['notice_owed_by'];
  required: number;
  given: number;
  compensation?: { amount: number; basis: string; days: number | null };
}

/** A monthly allowance of an employee, or (code HOUSING) what the formula gives for the housing of his contract. */
export type MockPay = Omit<SettlementWagePart, 'in_award' | 'in_leave'>;

interface ExitSaid {
  input: SettlementExitLinesInput;
  /** The amounts the confirmations were given for. */
  owed: number;
  pay: number;
  compensation: number;
}

export interface EosDb {
  /** The rules version in use: its first day, and what of it is below the legal minimum (T-0290). */
  rules: { from: string; below: NonNullable<Settlement['rules_below_law']> };
  loans: LoansDb;
  /** Where the un-returned custody comes from (none without it). */
  custody: CustodyDb | null;
  settlements: Settlement[];
  /** Custody resolution per settlement (charges + waiver reason), as the backend stores it. */
  resolutions: Map<string, { charges: CustodyCharge[]; reason: string | null }>;
  /** The un-returned assignment ids frozen at submit, per settlement. */
  frozen: Map<string, string[]>;
  /** Settlements that belong to an exit case: their last working day and reason are changed on the case only. */
  fromExitCase: Set<string>;
  /** Settlements whose amounts changed after HR confirmed them; a recalculation takes the settlement out. */
  outdatedConfirmation: Set<string>;
  /** The exit case of a settlement, and what HR said about its exit lines. */
  exits: Map<string, MockExit>;
  exitSaid: Map<string, ExitSaid>;
  /** By employee. */
  pay: Map<string, MockPay[]>;
  /** False: the company's rule leaves the other allowances of the contract out of the award; the built-in one counts them. */
  otherInAward: boolean;
  /** The company recorded its exemption from paying through a bank. */
  cashExempt: boolean;
  /** The employee record of the signed-in person: nobody records the payment of his own settlement. */
  me: string | null;
  /** The signed-in person is the account owner: his own settlement is not refused to him. */
  owner: boolean;
  /** What was done by hand, per settlement (T-0290 S-G): additions and deductions, remarks, and every edit of an amount. */
  /** Approved trips and tickets that no run pays, per settlement (0181). */
  /** Leaves that are not final yet, by settlement (T-0153). */
  openLeaves?: Map<string, OpenLeave[]>;
  /** Settlements whose leave balance moved since they were calculated. */
  leaveMoved?: Set<string>;
  unpaid?: Map<string, { trips: NonNullable<Settlement['unpaid_trips']>['trips']; tickets: NonNullable<Settlement['unpaid_tickets']>['tickets'] }>;
  byHand: Map<string, { entries: SettlementEntry[]; remarks: SettlementRemark[]; edits: SettlementAmountChange[] }>;
  /** An item of the settlement that an unlocked run has as well, by its code. */
  inOpenRun: Set<string>;
  /** Where the files of an addition, a deduction or a remark are. */
  files: FilesDb | null;
  /** What was stored under each idempotency key. */
  paymentKeys: Map<string, { record: string; content: string }>;
  /** The last days to review of a settlement, and its reviews; `needsSheet`: none is sent before they are confirmed. */
  sheets: Map<string, MockSheet>;
  needsSheet: boolean;
  /** What the signed-in person may do with settlements, for the calls of that review. */
  rights: { read: boolean; manage: boolean };
  /** The months owed from before, and how each was settled (T-0280 S7). */
  months: Map<string, MockMonths>;
  /** The months of the last salary, by settlement (`settlementSalaryMock`). */
  salary: Map<string, SalaryMonth[]>;
  /** The changed attendance days of a leaver, by settlement (`settlementDifferencesMock`). */
  differences: Map<string, MockDifference[]>;
  seq: number;
}

export function createEosDb({ loans = createLoansDb(), custody = null }: { loans?: LoansDb; custody?: CustodyDb | null } = {}): EosDb {
  return { rules: { from: '2005-01-01', below: [] }, loans, custody, settlements: [], resolutions: new Map(), frozen: new Map(), fromExitCase: new Set(), outdatedConfirmation: new Set(), exits: new Map(), exitSaid: new Map(), pay: new Map(), otherInAward: true, cashExempt: false, me: null, owner: false, byHand: new Map(), inOpenRun: new Set(), files: null, paymentKeys: new Map(), months: new Map(), differences: new Map(), salary: new Map(), sheets: new Map(), needsSheet: false, rights: { read: true, manage: true }, seq: 0 };
}

/** The OPEN custody assignments of an employee, oldest first (`custody::clearance::outstanding_of`). */
function outstandingCustody(db: EosDb, employeeId: string) {
  return (db.custody?.assignments ?? [])
    .filter((item) => item.employee_id === employeeId && item.status === 'OPEN')
    .sort((a, b) => a.assigned_on.localeCompare(b.assigned_on));
}

/**
 * The approvals decision: approved → CONFIRMED; rejected → back to DRAFT (like the backend job).
 * Approved while the un-returned custody differs from the list frozen at submit → DRAFT + CUSTODY_CHANGED.
 */
export function decideSettlement(db: EosDb, id: string, outcome: 'APPROVED' | 'REJECTED'): void {
  const settlement = db.settlements.find((candidate) => candidate.id === id);
  if (settlement?.status !== 'PENDING_APPROVAL') return;
  // It keeps its last request, which says who refused it and why.
  const toDraft = { status: 'DRAFT' };
  const now = outstandingCustody(db, settlement.employee_id).map((item) => item.id);
  const frozen = db.frozen.get(id) ?? [];
  const changed = now.length !== frozen.length || now.some((item) => !frozen.includes(item));
  if (outcome === 'APPROVED' && changed) Object.assign(settlement, toDraft, { warnings: [...settlement.warnings, 'CUSTODY_CHANGED'] });
  else if (outcome === 'APPROVED' && wageChanged(db, settlement)) Object.assign(settlement, toDraft, { warnings: [...settlement.warnings, 'WAGE_CHANGED'] });
  else if (outcome === 'APPROVED' && db.leaveMoved?.has(id)) Object.assign(settlement, toDraft, { warnings: [...settlement.warnings, 'LEAVE_BALANCE_CHANGED'] });
  else if (outcome === 'APPROVED') Object.assign(settlement, { status: 'CONFIRMED', confirmed_at: T0 });
  else Object.assign(settlement, toDraft);
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

class Invalid extends Error {
  readonly details: Array<{ field: string; code: string }>;
  constructor(details: Array<{ field: string; code: string }>) {
    super('invalid');
    this.details = details;
  }
}

function employeeOf(db: EosDb, id: string) {
  const people = db.loans.people;
  const index = people.employees.findIndex((employee) => employee.id === id);
  return { index, employee: people.employees[index] };
}

const contractOf = (db: EosDb, employeeId: string) => db.loans.people.contracts.get(employeeId)?.at(-1);

/** What the last wage is made of (`eos::wage::LastWage::parts`), with the rules of the company: the leave leaves out nothing. */
function wageParts(db: EosDb, employeeId: string): SettlementWagePart[] {
  const contract = contractOf(db, employeeId);
  if (!contract) return [];
  const pay = db.pay.get(employeeId) ?? [];
  const housing = pay.find(({ code }) => code === 'HOUSING');
  const plain = (code: string, amount: number) => ({ code, name_ar: null, name_en: null, amount, entered: amount, in_award: code !== 'OTHER' || db.otherInAward, in_leave: true });
  return [
    plain('BASIC', contract.basic_salary),
    // Never less than the contract.
    { ...plain('HOUSING', contract.housing_allowance), amount: Math.max(contract.housing_allowance, housing?.amount ?? 0), ...(housing?.formula_stopped ? { formula_stopped: true } : {}) },
    plain('OTHER', contract.other_allowances),
    ...pay.filter((one) => one !== housing).map((one) => ({ ...one, in_award: true, in_leave: true })),
  ].filter(({ amount, entered, ...part }) => amount > 0 || entered > 0 || ('formula_stopped' in part && part.formula_stopped));
}

/** The wage of now is not the one it was calculated with. Once sent only an amount that was entered counts (`settlements::wage_changed`). */
function wageChanged(db: EosDb, settlement: Settlement): boolean {
  const now = wageParts(db, settlement.employee_id);
  const sent = settlement.status !== 'DRAFT';
  if (!contractOf(db, settlement.employee_id)) return sent || settlement.wage_base > 0;
  if (!settlement.wage_parts) return now.some((part) => part.formula_stopped) || now.reduce((sum, part) => sum + (part.in_award ? part.amount : 0), 0) !== settlement.wage_base;
  const key = (parts: SettlementWagePart[]) =>
    JSON.stringify(sent ? parts.filter(({ entered }) => entered > 0).map(({ code, entered }) => [code, entered]) : parts.map(({ code, amount, formula_stopped }) => [code, amount, formula_stopped === true]));
  return key(settlement.wage_parts) !== key(now);
}

/** A person as the server names him. */
function personRef(people: PeopleDb, id: string): Settlement['employee'] {
  const one = people.employees.find((employee) => employee.id === id);
  return one && { id: one.id, employee_code: one.employee_code, full_name_ar: one.full_name_ar, full_name_en: one.full_name_en };
}

/** The parts both the list and one settlement carry: whose it is, and the ways it may be paid in. */
const common = (db: EosDb, settlement: Settlement): Settlement => ({ ...settlement, attendance_sheet: sheetOf(db, settlement), employee: personRef(db.loans.people, settlement.employee_id), payment_methods: db.cashExempt ? ['BANK_TRANSFER', 'CASH'] : ['BANK_TRANSFER'] });

const SETTLEMENTS_PER_PAGE = 50;
const PEOPLE_FILTERS = ['q', 'legal_entity_id', 'org_unit_id', 'position_id', 'work_location_id', 'nationality'];

/** What the list and its file find, in the order asked for (`settlement_list`), or the refusal. */
function searched(db: EosDb, query: URLSearchParams): Settlement[] | Response {
  const [from, to] = [query.get('last_day_from'), query.get('last_day_to')];
  if (from && to && to < from) return error(400, 'VALIDATION_FAILED', [{ field: 'last_day_to', code: 'BEFORE_FROM' }]);
  const asked = new URLSearchParams([...query].filter(([key]) => PEOPLE_FILTERS.includes(key)));
  const people = matching(db.loans.people, asked).map(({ id }) => id);
  const statuses = query.get('status')?.split(',');
  const sheets = query.get('attendance_sheet')?.split(',');
  const overdue = (s: Settlement) => s.status !== 'CANCELLED' && s.net_amount > 0 && !s.payment && !!s.due_by && s.due_by < db.loans.today;
  const is = (key: string, value: boolean) => !query.get(key) || query.get(key) === String(value);
  const sort = query.get('sort') ?? 'CREATED';
  const sign = query.get('order') === 'ASC' ? 1 : -1;
  const key = (s: Settlement) => (sort === 'NET_AMOUNT' ? s.net_amount : sort === 'LAST_WORKING_DAY' ? Date.parse(s.last_working_day) : sort === 'EMPLOYEE' ? people.indexOf(s.employee_id) : db.settlements.indexOf(s));
  return db.settlements
    .filter(
      (s) =>
        people.includes(s.employee_id) &&
        (!statuses || statuses.includes(s.status)) &&
        (!query.get('employee_id') || query.get('employee_id') === s.employee_id) &&
        (!from || s.last_working_day >= from) &&
        (!to || s.last_working_day <= to) &&
        (!sheets || sheets.includes(sheetOf(db, s)!.state)) &&
        is('paid', !!s.payment) &&
        is('overdue', overdue(s)),
    )
    .sort((a, b) => sign * (key(a) - key(b)));
}

/**
 * The answer of a change: what is worked out only when a settlement is read on its own is empty in it. That of sending (`sent`) names
 * the months, which it had to look at, and never what the last days say. `leaves`: creating and recalculating name the open leaves too.
 */
function asAnswered(db: EosDb, settlement: Settlement, sent = false, leaves = sent): Settlement {
  const codes = [...sheetWarnings(db, settlement), ...(leaves ? [] : ['LEAVE_WAITING']), ...(sent ? [] : [...monthsOf(db, settlement).codes, 'BUSINESS_TRIPS_UNPAID', 'FLIGHT_TICKETS_UNPAID'])];
  const read = asRead(db, settlement);
  return { ...read, ...(leaves ? {} : { open_leaves: [] }), ...(sent ? {} : { owed_months: [], answered_months: [], unpaid_trips: null, unpaid_tickets: null }), attendance_sheet: { state: read.attendance_sheet!.state, changed: false }, warnings: read.warnings.filter((code) => !codes.includes(code)) };
}

/** One settlement as it is read: with WAGE_CHANGED while it is not confirmed. The list does not say it. */
function asRead(db: EosDb, settlement: Settlement): Settlement {
  const open = settlement.status === 'DRAFT' || settlement.status === 'PENDING_APPROVAL';
  const { codes, ...months } = monthsOf(db, settlement);
  const leaves = settlement.status === 'CANCELLED' ? [] : (db.openLeaves?.get(settlement.id) ?? []);
  const read = {
    ...common(db, settlement),
    ...months,
    open_leaves: leaves,
    warnings: [...settlement.warnings, ...codes, ...sheetWarnings(db, settlement), ...(leaves.length > 0 ? ['LEAVE_WAITING'] : [])],
    entries: settlement.entries?.map((entry) => ({ ...entry, ...fileCounts(db.files ?? undefined, 'eos_settlement_entry', entry.id) })),
    remarks: settlement.remarks?.map((remark) => ({ ...remark, ...fileCounts(db.files ?? undefined, 'eos_settlement_remark', remark.id) })),
  };
  if (open && !settlement.warnings.includes('LEAVE_BALANCE_CHANGED') && db.leaveMoved?.has(settlement.id)) read.warnings.push('LEAVE_BALANCE_CHANGED');
  return open && !settlement.warnings.includes('WAGE_CHANGED') && wageChanged(db, settlement) ? { ...read, warnings: [...read.warnings, 'WAGE_CHANGED'] } : read;
}

function compute(db: EosDb, input: Pick<SettlementInput, 'employee_id' | 'termination_type' | 'last_working_day'>, settlementId?: string) {
  const { index, employee } = employeeOf(db, input.employee_id);
  if (settlementId) db.leaveMoved?.delete(settlementId);
  if (!employee) throw new Invalid([{ field: 'employee_id', code: 'NOT_FOUND' }]);
  if (!ALL_TERMINATION_TYPES.includes(input.termination_type)) throw new Invalid([{ field: 'termination_type', code: 'INVALID_VALUE' }]);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(input.last_working_day ?? '')) throw new Invalid([{ field: 'last_working_day', code: 'INVALID_FORMAT' }]);
  if (input.last_working_day < employee.hire_date) throw new Invalid([{ field: 'last_working_day', code: 'BEFORE_HIRE_DATE' }]);
  const contract = contractOf(db, employee.id);
  const parts = wageParts(db, employee.id);
  const of = (code: string) => parts.find((part) => part.code === code)?.amount ?? 0;
  const wage = { basic: of('BASIC'), housing: of('HOUSING'), other: of('OTHER'), allowances: parts.reduce((sum, { code, amount }) => sum + (['BASIC', 'HOUSING', 'OTHER'].includes(code) ? 0 : amount), 0) };
  const result = calculateSettlement({
    termination_type: input.termination_type,
    hire_date: employee.hire_date,
    last_working_day: input.last_working_day,
    wage,
    leave_days_x100: 500 + (index % 5) * 350,
    loan_outstanding: outstandingFor(db.loans, employee.id),
    other_in_award: db.otherInAward,
  });
  if (!contract) result.warnings.unshift('NO_CONTRACT');
  if (db.rules.below.length > 0) result.warnings.unshift('RULES_BELOW_LAW');
  if (parts.some((part) => part.formula_stopped)) result.warnings.push('FORMULA_STOPPED');
  // Custody: charges of items returned since drop out; the rest is deducted; uncharged items need a waiver.
  const resolution = (settlementId ? db.resolutions.get(settlementId) : undefined) ?? { charges: [], reason: null };
  const custody: CustodyItem[] = outstandingCustody(db, employee.id).map((item) => ({
    assignment_id: item.id,
    asset_id: item.asset_id,
    asset_code: item.asset_code,
    category: item.category,
    assigned_on: item.assigned_on,
    book_value: item.value ?? 0,
    charge: resolution.charges.find((charge) => charge.assignment_id === item.id)?.amount ?? null,
  }));
  const deduction = custody.reduce((sum, item) => sum + (item.charge ?? 0), 0);
  if (deduction > 0) result.lines.push({ code: 'CUSTODY_CHARGE', kind: 'DEDUCTION', amount: deduction, quantity: null, unit: null, rate: null });
  const exit = exitLines(db, settlementId, input.last_working_day, wage.basic + wage.housing + wage.other + wage.allowances);
  result.lines.push(...exit.lines);
  let net = result.net_amount - deduction + exit.fields.notice_pay + exit.fields.compensation - exit.fields.notice_owed;
  // What was done by hand comes last (`settlement_amounts::ByHand::apply`): an edited amount is paid instead of the calculated one.
  const hand = settlementId ? byHandOf(db, settlementId) : null;
  const award = editInForce(hand?.edits, 'AWARD', result.award_amount);
  const leave = editInForce(hand?.edits, 'LEAVE', result.leave_encashment);
  for (const [code, edit, calculated] of [['AWARD_EDITED', award, result.award_amount], ['LEAVE_EDITED', leave, result.leave_encashment]] as const) {
    const more = edit ? edit.amount - calculated : 0;
    if (more !== 0) result.lines.push({ code, kind: more > 0 ? 'EARNING' : 'DEDUCTION', amount: Math.abs(more), quantity: null, unit: null, rate: null });
  }
  const sumOf = (kind: EntryKind) => (hand?.entries ?? []).reduce((sum, entry) => sum + (entry.kind === kind ? entry.amount : 0), 0);
  const outside = (hand?.entries ?? []).reduce((sum, entry) => sum + (entry.payment_way === 'OUTSIDE_RUN' ? entry.amount : 0), 0);
  const additions = sumOf('ADDITION') - outside;
  const deductions = sumOf('DEDUCTION');
  net += (award?.amount ?? result.award_amount) - result.award_amount + (leave?.amount ?? result.leave_encashment) - result.leave_encashment + additions - deductions;
  const attendance = differencesIn(db, settlementId);
  result.lines.push(...attendance.lines);
  net += attendance.net;
  const salary = salaryIn(db, settlementId);
  result.lines.push(...salary.lines);
  net += salary.net;
  const open = custody.some((item) => item.charge === null);
  const warnings = result.warnings.filter((warning) => warning !== 'NET_NEGATIVE');
  if (net < 0) warnings.push('NET_NEGATIVE');
  if (open) warnings.push(resolution.reason ? 'CUSTODY_WAIVED' : 'CUSTODY_OUTSTANDING');
  warnings.push(...exit.warnings);
  warnings.push(...attendance.warnings, ...salary.warnings);
  if (award?.outdated || leave?.outdated) warnings.push('EDIT_OUTDATED');
  if (hand?.entries.some(({ code }) => db.inOpenRun.has(code))) warnings.push('ENTRY_IN_OPEN_RUN');
  const held = settlementId ? db.unpaid?.get(settlementId) : undefined;
  const taken = (id: string) => hand?.entries.some(({ request }) => request?.request_id === id) ?? false;
  const unpaidOf = <T extends { amount: number }>(all: T[], code: string) => ({ count: all.length, amount: all.reduce((sum, { amount }) => sum + amount, 0), by_hand: (hand?.entries ?? []).reduce((sum, entry) => sum + (entry.code === code && !entry.request ? entry.amount : 0), 0) });
  const trips = (held?.trips ?? []).filter(({ trip_id }) => !taken(trip_id));
  const tickets = (held?.tickets ?? []).filter(({ ticket_request_id }) => !taken(ticket_request_id));
  if (trips.length > 0) warnings.push('BUSINESS_TRIPS_UNPAID');
  if (tickets.length > 0) warnings.push('FLIGHT_TICKETS_UNPAID');
  // A payslip that is not paid yet pays him a loan (T-0279 S5).
  if (onUnpaidPayslip(db.loans, employee.id)) warnings.push('LOAN_PAYOUT_IN_PAYROLL');
  // Information only (T-0163, spec 13 §7): the loan balance the settlement does not cover.
  const uncovered = Math.min(result.loan_deduction, Math.max(0, -net));
  return {
    ...result,
    ...exit.fields,
    ...attendance.fields,
    ...salary.fields,
    rules_effective_from: db.rules.from,
    rules_below_law: db.rules.below.length > 0 ? db.rules.below : undefined,
    wage_parts: parts,
    loan_covered: result.loan_deduction - uncovered,
    loan_uncovered: uncovered,
    award_calculated: result.award_amount,
    award_amount: award?.amount ?? result.award_amount,
    award_edit: award,
    leave_calculated: result.leave_encashment,
    leave_encashment: leave?.amount ?? result.leave_encashment,
    leave_edit: leave,
    entries: hand?.entries.map((entry) => ({ ...entry })) ?? [],
    remarks: hand?.remarks.map((remark) => ({ ...remark })) ?? [],
    additions_total: additions,
    additions_outside_total: outside,
    unpaid_trips: trips.length > 0 ? { ...unpaidOf(trips, 'ADD_READY_BUSINESS_TRIP'), trips } : null,
    unpaid_tickets: tickets.length > 0 ? { ...unpaidOf(tickets, 'ADD_READY_FLIGHT_TICKET'), tickets } : null,
    deductions_total: deductions,
    net_amount: net,
    warnings,
    custody,
    custody_deduction: deduction,
    custody_override_reason: open ? resolution.reason : null,
  };
}

function byHandOf(db: EosDb, id: string) {
  const known = db.byHand.get(id);
  if (known) return known;
  const none = { entries: [], remarks: [], edits: [] };
  db.byHand.set(id, none);
  return none;
}

/** The last edit of a part, or null when the calculated amount is paid. */
function editInForce(edits: readonly SettlementAmountChange[] | undefined, part: 'AWARD' | 'LEAVE', calculated: number): Settlement['award_edit'] {
  const last = edits?.filter((edit) => edit.part === part).at(-1);
  if (!last || last.is_calculated) return null;
  return { id: uuid('b7000000', edits!.indexOf(last) + 1), amount: last.amount, made_for: last.calculated, outdated: last.calculated !== calculated, below_calculated: Math.max(0, calculated - last.amount), reason: last.reason ?? '', edited_at: last.at, edited_by: last.by };
}

/** What the items of the company give for a settlement (`payroll::for_settlement`): a wage part or a run's own line is not among them. */
const itemsOf = (kind: EntryKind) =>
  ENTRY_TYPES[kind].map((code) => ({ code, kind, ...printedName(code), listed: true, ...(code === 'DED_READY_PENALTY' ? { also_taken_by_system: 'DISCIPLINARY_DEDUCTION' } : {}) }));

/** The exit lines of a settlement as the server's `calculate` builds them from the case and what HR said. */
function exitLines(db: EosDb, id: string | undefined, lastDay: string, wage: number) {
  const facts = id ? db.exits.get(id) : undefined;
  const said = id ? db.exitSaid.get(id) : undefined;
  const missing = facts ? Math.max(0, facts.required - facts.given) : 0;
  const money = Math.round((wage * missing) / 30);
  const owed = facts?.notice_owed_by === 'EMPLOYEE' ? money : 0;
  const pay = facts?.notice_owed_by === 'EMPLOYER' ? money : 0;
  const typed = said?.input.contract_compensation ?? null;
  const law = facts?.compensation;
  const compensation = law ? (typed ?? law.amount) : 0;
  const deduct = Boolean(said?.input.deduct_notice_owed) && owed > 0 && said?.owed === owed;
  const bothLines = pay > 0 && compensation > 0;
  const both = Boolean(said?.input.confirm_notice_and_compensation) && bothLines && said?.pay === pay && said.compensation === compensation;
  const notice = { quantity: missing, unit: 'DAYS' as const, rate: '1/30', wage_base: wage };
  const lines: Settlement['lines'] = [];
  if (pay > 0) lines.push({ code: 'NOTICE_PAY', kind: 'EARNING', amount: pay, ...notice });
  if (law && typed !== null) lines.push({ code: 'ART_77_COMPENSATION', kind: 'EARNING', amount: typed, quantity: null, unit: null, rate: 'CONTRACT_AMOUNT' });
  else if (law) lines.push({ code: 'ART_77_COMPENSATION', kind: 'EARNING', amount: law.amount, quantity: law.days, unit: 'DAYS', rate: law.basis, wage_base: wage });
  if (deduct) lines.push({ code: 'NOTICE_OWED', kind: 'DEDUCTION', amount: owed, ...notice });
  const dueBy = new Date(Date.parse(`${lastDay}T00:00:00Z`) + (facts?.initiated_by === 'EMPLOYEE' ? 14 : 7) * 86_400_000).toISOString().slice(0, 10);
  const exit: SettlementExit | null = facts
    ? {
        exit_case_id: uuid('b2000000', 1),
        initiated_by: facts.initiated_by,
        notice_owed_by: facts.notice_owed_by,
        notice_required_days: facts.required,
        notice_given_days: facts.given,
        notice_shortfall_days: missing,
        released_by_consent: false,
        wage_base: wage,
        notice_owed_calculated: owed,
        due_by: dueBy,
      }
    : null;
  return {
    lines,
    warnings: [...(owed > 0 && !deduct ? ['NOTICE_OWED_NOT_DEDUCTED'] : []), ...(bothLines ? ['NOTICE_AND_COMPENSATION_BOTH'] : [])],
    fields: {
      notice_pay: pay,
      compensation,
      contract_compensation: typed,
      notice_owed: deduct ? owed : 0,
      notice_owed_confirmed: deduct,
      notice_and_compensation_confirmed: both,
      ...(exit ? { exit, due_by: dueBy } : {}),
    },
  };
}

/** Demo and tests: calculates a settlement again, with what was put into `byHand`. */
export function recalculateMockSettlement(db: EosDb, settlement: Settlement): void {
  Object.assign(settlement, compute(db, settlement, settlement.id));
}

/** Demo and tests: ties a settlement to an exit case and recalculates it. */
export function giveMockExit(db: EosDb, settlement: Settlement, exit: MockExit): void {
  db.exits.set(settlement.id, exit);
  Object.assign(settlement, compute(db, settlement, settlement.id));
}

/** A new DRAFT settlement with what `compute` worked out, kept in the db. */
function stored(db: EosDb, input: SettlementInput, calculated: ReturnType<typeof compute>): Settlement {
  const now = new Date().toISOString();
  const settlement: Settlement = {
    id: uuid('b0000000', ++db.seq),
    employee_id: input.employee_id,
    termination_type: input.termination_type,
    last_working_day: input.last_working_day,
    status: 'DRAFT',
    ...calculated,
    approval_request_id: null,
    note: input.note ?? null,
    calculated_at: now,
    submitted_at: null,
    confirmed_at: null,
    created_at: now,
  };
  db.settlements.push(settlement);
  return settlement;
}

/** Demo and tests: a DRAFT settlement as `POST /v1/eos/settlements` would save it (an exit case makes one, T-0258). */
export function addMockSettlement(db: EosDb, input: SettlementInput): Settlement {
  return stored(db, input, compute(db, input));
}

export function createEosHandlers(db: EosDb): RequestHandler[] {
  const find = (id: string) => db.settlements.find((settlement) => settlement.id === id);
  const guard = (run: () => Response) => {
    try {
      return run();
    } catch (failure) {
      if (failure instanceof Invalid) return error(422, 'VALIDATION_FAILED', failure.details);
      throw failure;
    }
  };
  const notDraft = () => error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_DRAFT' }]);
  const own = (settlement: Settlement) => db.me !== null && db.me === settlement.employee_id && !db.owner;
  const refuseOwn = () => error(400, 'VALIDATION_FAILED', [{ field: 'settlement_id', code: 'OWN_SETTLEMENT' }]);
  const invalid = (field: string, code: string) => error(400, 'VALIDATION_FAILED', [{ field, code }]);
  const conflict = (field: string, code: string) => error(409, 'CONFLICT', [{ field, code }]);
  const size = (text: string) => [...text].length;
  /** A change of a draft by hand: 404, NOT_DRAFT and his own first, then what it does; the answer is the settlement calculated again. */
  const change = (id: unknown, run: (settlement: Settlement, hand: ReturnType<typeof byHandOf>) => Response | null) => {
    const settlement = find(String(id));
    if (!settlement) return error(404, 'NOT_FOUND');
    if (settlement.status !== 'DRAFT') return notDraft();
    if (own(settlement)) return refuseOwn();
    const refused = run(settlement, byHandOf(db, settlement.id));
    if (refused) return refused;
    Object.assign(settlement, compute(db, settlement, settlement.id), { calculated_at: new Date().toISOString() });
    return HttpResponse.json(asAnswered(db, settlement));
  };
  /** Stored before under this key: null = not yet. */
  const replay = (settlement: Settlement, key: string, same: (id: string) => boolean) => {
    const known = db.paymentKeys.get(key);
    if (!known) return null;
    return same(known.record) ? HttpResponse.json(asAnswered(db, settlement)) : conflict('idempotency_key', 'KEY_REUSED');
  };
  const entryProblem = (amount: number, note: string | null) => (amount < 1 || amount > 100_000_000_000 ? invalid('amount', 'OUT_OF_RANGE') : note && size(note) > 500 ? invalid('note', 'TOO_LONG') : null);
  const bodyWrong = (body: string) => (size(body) < 1 || size(body) > 1000 ? invalid('body', 'LENGTH') : null);
  return [
    ...createSettlementSheetHandlers(db),
    http.get('*/v1/eos/settlements', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const found = searched(db, query);
      if (found instanceof Response) return found;
      const size = Number(query.get('limit') ?? SETTLEMENTS_PER_PAGE);
      const start = Number(query.get('cursor') ?? 0);
      const more = start + size < found.length;
      return HttpResponse.json({ items: found.slice(start, start + size).map((one) => common(db, one)), total: found.length, page: { has_more: more, next_cursor: more ? String(start + size) : null } });
    }),
    // Plain text instead of a workbook: the numbers of the people in the order of the list.
    http.get('*/v1/eos/settlements/xlsx', ({ request }) => {
      const found = searched(db, new URL(request.url).searchParams);
      if (found instanceof Response) return found;
      return new HttpResponse(new Blob([found.map((one) => common(db, one).employee?.employee_code).join('\n')], { type: 'text/plain' }));
    }),
    http.post('*/v1/eos/settlements', async ({ request }) => {
      const input = (await request.json()) as SettlementInput;
      return guard(() => {
        if ((input.note ?? '').length > 500) throw new Invalid([{ field: 'note', code: 'TOO_LONG' }]);
        const calculated = compute(db, input);
        if (db.settlements.some((s) => s.employee_id === input.employee_id && (s.status === 'DRAFT' || s.status === 'PENDING_APPROVAL'))) {
          return error(409, 'CONFLICT', [{ field: 'employee_id', code: 'OPEN_SETTLEMENT' }]);
        }
        const settlement = stored(db, input, calculated);
        return HttpResponse.json(asAnswered(db, settlement, false, true), { status: 201 });
      });
    }),
    http.get('*/v1/eos/settlements/:id/document', ({ params }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      const { employee } = employeeOf(db, settlement.employee_id);
      const entity = MOCK_LEGAL_ENTITIES.find((candidate) => candidate.id === employee?.legal_entity_id) ?? MOCK_LEGAL_ENTITIES[0]!;
      const body: SettlementDocument = {
        settlement: asRead(db, settlement),
        employee: {
          employee_code: employee?.employee_code ?? '',
          full_name_ar: employee?.full_name_ar ?? '',
          full_name_en: employee?.full_name_en ?? '',
          hire_date: employee?.hire_date ?? '',
        },
        legal_entity: { name_ar: entity.name_ar, name_en: entity.name_en },
        is_draft: settlement.status !== 'CONFIRMED',
        generated_on: db.loans.today,
      };
      return HttpResponse.json(body);
    }),
    http.get('*/v1/eos/settlements/:id', ({ params }) => {
      const settlement = find(String(params.id));
      return settlement ? HttpResponse.json(asRead(db, settlement)) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/eos/settlements/:id/recalculate', async ({ params, request }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      if (own(settlement)) return refuseOwn();
      const input = ((await request.json().catch(() => ({}))) ?? {}) as RecalculateInput;
      if (db.fromExitCase.has(settlement.id) || db.exits.has(settlement.id)) {
        // The first changed term, the last working day before the reason, as the server answers.
        const changed = (['last_working_day', 'termination_type'] as const).find((field) => input[field] != null && input[field] !== settlement[field]);
        if (changed) return error(409, 'CONFLICT', [{ field: changed, code: 'TERMS_FROM_EXIT_CASE' }]);
      }
      return guard(() => {
        const terms = {
          employee_id: settlement.employee_id,
          termination_type: input.termination_type ?? settlement.termination_type,
          last_working_day: input.last_working_day ?? settlement.last_working_day,
        };
        Object.assign(settlement, terms, compute(db, terms, settlement.id), { calculated_at: new Date().toISOString() });
        db.outdatedConfirmation.delete(settlement.id);
        return HttpResponse.json(asAnswered(db, settlement, false, true));
      });
    }),
    http.put('*/v1/eos/settlements/:id/custody', async ({ params, request }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      if (own(settlement)) return refuseOwn();
      const input = (await request.json()) as SettlementCustodyInput;
      const charges = input.charges ?? [];
      const reason = input.override_reason?.trim() || null;
      const details: Array<{ field: string; code: string }> = [];
      if (charges.length > 100) details.push({ field: 'charges', code: 'TOO_MANY' });
      charges.forEach((charge, i) => {
        if (charge.amount < 1 || charge.amount > 100_000_000_000) details.push({ field: `charges[${i}].amount`, code: 'OUT_OF_RANGE' });
        if (charges.slice(0, i).some((c) => c.assignment_id === charge.assignment_id)) details.push({ field: `charges[${i}].assignment_id`, code: 'DUPLICATE' });
      });
      if (reason && reason.length < 10) details.push({ field: 'override_reason', code: 'TOO_SHORT' });
      if (reason && reason.length > 1000) details.push({ field: 'override_reason', code: 'TOO_LONG' });
      if (details.length > 0) return error(400, 'VALIDATION_FAILED', details);
      const open = outstandingCustody(db, settlement.employee_id).map((item) => item.id);
      const stale = charges.flatMap((charge, i) =>
        open.includes(charge.assignment_id) ? [] : [{ field: `charges[${i}].assignment_id`, code: 'NOT_OUTSTANDING' }],
      );
      if (stale.length > 0) return error(409, 'CONFLICT', stale);
      db.resolutions.set(settlement.id, { charges, reason });
      Object.assign(settlement, compute(db, settlement, settlement.id), { calculated_at: new Date().toISOString() });
      return HttpResponse.json(asAnswered(db, settlement));
    }),
    http.put('*/v1/eos/settlements/:id/exit-lines', async ({ params, request }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      const input = (await request.json()) as SettlementExitLinesInput;
      const typed = input.contract_compensation ?? null;
      if (typed !== null && (typed < 1 || typed > 100_000_000_000)) return error(400, 'VALIDATION_FAILED', [{ field: 'contract_compensation', code: 'OUT_OF_RANGE' }]);
      if (settlement.status !== 'DRAFT') return notDraft();
      if (own(settlement)) return refuseOwn();
      if (typed !== null && settlement.termination_type !== 'ART_77_UNLAWFUL') return error(400, 'VALIDATION_FAILED', [{ field: 'contract_compensation', code: 'NOT_FOR_TYPE' }]);
      const before = db.exitSaid.get(settlement.id);
      const today = compute(db, settlement, settlement.id);
      const changed = [
        { field: 'seen_notice_owed', seen: input.seen_notice_owed, now: today.exit?.notice_owed_calculated ?? 0 },
        { field: 'seen_notice_pay', seen: input.seen_notice_pay, now: today.notice_pay },
        { field: 'seen_compensation', seen: input.seen_compensation, now: today.compensation },
      ].filter(({ seen, now }) => seen != null && seen !== now);
      if (changed.length > 0) return error(409, 'CONFLICT', changed.map(({ field }) => ({ field, code: 'AMOUNTS_CHANGED' })));
      // The confirmations are given for the amounts of this answer.
      db.exitSaid.set(settlement.id, { input, owed: 0, pay: 0, compensation: 0 });
      const fresh = compute(db, settlement, settlement.id);
      const owed = fresh.exit?.notice_owed_calculated ?? 0;
      const details: Array<{ field: string; code: string }> = [];
      if (input.deduct_notice_owed && owed === 0) details.push({ field: 'deduct_notice_owed', code: 'NOTHING_OWED' });
      if (input.confirm_notice_and_compensation && !(fresh.notice_pay > 0 && fresh.compensation > 0)) details.push({ field: 'confirm_notice_and_compensation', code: 'NOT_BOTH_LINES' });
      if (details.length > 0) {
        if (before) db.exitSaid.set(settlement.id, before);
        else db.exitSaid.delete(settlement.id);
        return error(400, 'VALIDATION_FAILED', details);
      }
      db.exitSaid.set(settlement.id, { input, owed, pay: fresh.notice_pay, compensation: fresh.compensation });
      Object.assign(settlement, compute(db, settlement, settlement.id), { calculated_at: new Date().toISOString() });
      return HttpResponse.json(asAnswered(db, settlement));
    }),
    http.post('*/v1/eos/settlements/:id/submit', async ({ params, request }) => {
      const settlement = find(String(params.id));
      const text = await request.text();
      const seen = text ? ((JSON.parse(text) as { seen_open_leaves?: string[] } | null)?.seen_open_leaves ?? []) : [];
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      if (own(settlement)) return refuseOwn();
      const fresh = compute(db, settlement, settlement.id);
      // As on the server: a refusal about the exit lines stores nothing of the recalculation.
      const takenBack =
        (settlement.notice_owed_confirmed && !fresh.notice_owed_confirmed) || (settlement.notice_and_compensation_confirmed && !fresh.notice_and_compensation_confirmed);
      if (!fresh.warnings.includes('CUSTODY_OUTSTANDING')) {
        const wage = ['NO_CONTRACT', 'FORMULA_STOPPED'].find((code) => fresh.warnings.includes(code));
        if (wage) return error(409, 'CONFLICT', [{ field: 'wage', code: wage }]);
        if (fresh.warnings.includes('RULES_BELOW_LAW')) return error(409, 'CONFLICT', [{ field: 'rules', code: 'RULES_BELOW_LAW' }]);
        const stale = fresh.award_edit?.outdated ? 'award' : fresh.leave_edit?.outdated ? 'leave' : null;
        if (stale) return conflict(stale, 'EDIT_OUTDATED');
        if (fresh.warnings.includes('ATTENDANCE_CHOICE_OUTDATED')) return conflict('attendance_lines', 'ATTENDANCE_CHOICE_OUTDATED');
        if ((fresh.attendance_to_take ?? 0) > (settlement.attendance_to_take ?? 0)) return conflict('attendance_lines', 'ATTENDANCE_LINES_CHANGED');
        if (fresh.warnings.includes('SALARY_NOT_CALCULATED')) return conflict('salary_months', 'SALARY_NOT_CALCULATED');
        if (fresh.salary_to_pay !== settlement.salary_to_pay || fresh.salary_to_take !== settlement.salary_to_take) return conflict('salary_months', 'SALARY_CHANGED');
        if (takenBack) return error(409, 'CONFLICT', [{ field: 'exit_lines', code: 'CONFIRMATION_OUTDATED' }]);
        if (fresh.warnings.includes('NOTICE_AND_COMPENSATION_BOTH') && !fresh.notice_and_compensation_confirmed) {
          return error(409, 'CONFLICT', [{ field: 'exit_lines', code: 'NOTICE_AND_COMPENSATION_BOTH' }]);
        }
      }
      Object.assign(settlement, fresh);
      if (settlement.warnings.includes('CUSTODY_OUTSTANDING')) return error(409, 'CONFLICT', [{ field: 'custody', code: 'CUSTODY_OUTSTANDING' }]);
      leaves(db.loans, settlement.employee_id);
      if (onUnpaidPayslip(db.loans, settlement.employee_id)) return error(409, 'CONFLICT', [{ field: 'loans', code: 'LOAN_PAYOUT_IN_PAYROLL' }]);
      if (db.outdatedConfirmation.has(settlement.id)) return error(409, 'CONFLICT', [{ field: 'exit_lines', code: 'CONFIRMATION_OUTDATED' }]);
      const owed = monthsStop(db, settlement, 'send');
      if (owed.length > 0) return error(409, 'CONFLICT', owed);
      const leaves = db.openLeaves?.get(settlement.id) ?? [];
      if (leaves.some(({ decided }) => decided)) return conflict('open_leaves', 'LEAVE_NOT_APPLIED');
      if (holdsBalance(leaves)) return conflict('open_leaves', 'OPEN_LEAVES_HOLD_BALANCE');
      if (leaves.some(({ id }) => !seen.includes(id))) return conflict('open_leaves', 'OPEN_LEAVES_UNSEEN');
      const sheet = sheetStops(db, settlement);
      if (sheet) return conflict('attendance_sheet', sheet);
      db.frozen.set(settlement.id, outstandingCustody(db, settlement.employee_id).map((item) => item.id));
      settlement.warnings = settlement.warnings.filter((code) => code !== 'LOAN_PAYOUT_IN_PAYROLL');
      Object.assign(settlement, { status: 'PENDING_APPROVAL', submitted_at: new Date().toISOString(), approval_request_id: uuid('b1000000', ++db.seq) });
      return HttpResponse.json(asAnswered(db, settlement, true));
    }),
    http.post('*/v1/eos/settlements/:id/payment', async ({ params, request }) => {
      const settlement = find(String(params.id));
      const { idempotency_key: key, ...input } = (await request.json()) as SettlementPaymentInput;
      const details: Array<{ field: string; code: string }> = [];
      const why = input.method_reason?.trim() || null;
      const reference = input.reference?.trim() || null;
      if (input.paid_on > db.loans.today) details.push({ field: 'paid_on', code: 'FUTURE_DATE' });
      if (!reference && input.method !== 'CASH') details.push({ field: 'reference', code: 'REFERENCE_REQUIRED' });
      if (why && input.method === 'BANK_TRANSFER') details.push({ field: 'method_reason', code: 'NOT_ALLOWED' });
      if (!why && input.method !== 'BANK_TRANSFER') details.push({ field: 'method_reason', code: 'METHOD_REASON_REQUIRED' });
      if (details.length > 0) return error(400, 'VALIDATION_FAILED', details);
      if (!settlement) return error(404, 'NOT_FOUND');
      const content = JSON.stringify([settlement.id, input.paid_on, input.method, reference, why, input.payee_note?.trim() || null]);
      const known = db.paymentKeys.get(key);
      if (known) {
        const live = settlement.payment?.id === known.record && known.content === content;
        return live ? HttpResponse.json(asAnswered(db, settlement)) : error(409, 'CONFLICT', [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
      }
      if (db.me === settlement.employee_id) return error(400, 'VALIDATION_FAILED', [{ field: 'settlement_id', code: 'OWN_SETTLEMENT' }]);
      if (settlement.status !== 'CONFIRMED') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CONFIRMED' }]);
      if (settlement.payment) return error(409, 'CONFLICT', [{ field: 'payment', code: 'ALREADY_PAID' }]);
      if (settlement.net_amount <= 0) return error(409, 'CONFLICT', [{ field: 'net_amount', code: 'NOTHING_TO_PAY' }]);
      const owed = monthsStop(db, settlement, 'pay');
      if (owed.length > 0) return error(409, 'CONFLICT', owed);
      if (input.method === 'CHEQUE') return error(400, 'VALIDATION_FAILED', [{ field: 'method', code: 'NOT_OFFERED' }]);
      if (input.method === 'CASH' && !db.cashExempt) return error(400, 'VALIDATION_FAILED', [{ field: 'method', code: 'CASH_NOT_EXEMPT' }]);
      const id = uuid('b3000000', ++db.seq);
      settlement.payment = {
        id,
        amount: settlement.net_amount,
        paid_on: input.paid_on,
        method: input.method,
        reference,
        method_reason: why,
        payee_note: input.payee_note?.trim() || null,
        recorded_by_membership_id: MOCK_ME,
        recorded_by: loanActor(db.loans),
        recorded_at: new Date().toISOString(),
      };
      if (input.paid_on < settlement.last_working_day) settlement.warnings = [...settlement.warnings, 'PAID_BEFORE_LAST_DAY'];
      db.paymentKeys.set(key, { record: id, content });
      return HttpResponse.json(asAnswered(db, settlement));
    }),
    http.post('*/v1/eos/settlements/:id/payment/reversal', async ({ params, request }) => {
      const settlement = find(String(params.id));
      const input = (await request.json()) as SettlementPaymentReversalInput;
      const reason = input.reason.trim();
      if (reason.length < 10 || reason.length > 300) return error(400, 'VALIDATION_FAILED', [{ field: 'reason', code: reason ? 'LENGTH' : 'REQUIRED' }]);
      if (!settlement) return error(404, 'NOT_FOUND');
      const content = JSON.stringify([input.payment_id, reason]);
      const known = db.paymentKeys.get(input.idempotency_key);
      if (known) return known.content === content ? HttpResponse.json(asAnswered(db, settlement)) : error(409, 'CONFLICT', [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
      if (db.me === settlement.employee_id) return error(400, 'VALIDATION_FAILED', [{ field: 'settlement_id', code: 'OWN_SETTLEMENT' }]);
      const reversals = settlement.payment_reversals ?? [];
      if (reversals.some(({ payment }) => payment.id === input.payment_id)) return error(409, 'CONFLICT', [{ field: 'payment_id', code: 'ALREADY_REVERSED' }]);
      const payment = settlement.payment;
      if (payment?.id !== input.payment_id) return error(400, 'VALIDATION_FAILED', [{ field: 'payment_id', code: 'NOT_FOUND' }]);
      const id = uuid('b4000000', ++db.seq);
      settlement.payment_reversals = [...reversals, { id, payment: payment!, reason, reversed_by_membership_id: MOCK_ME, reversed_by: loanActor(db.loans), reversed_at: new Date().toISOString() }];
      settlement.payment = null;
      settlement.warnings = settlement.warnings.filter((code) => code !== 'PAID_BEFORE_LAST_DAY');
      db.paymentKeys.set(input.idempotency_key, { record: id, content });
      return HttpResponse.json(asAnswered(db, settlement));
    }),
    http.get('*/v1/eos/settlements/:id/items', ({ params, request }) => {
      if (!find(String(params.id))) return error(404, 'NOT_FOUND');
      const query = new URL(request.url).searchParams;
      return HttpResponse.json({ items: itemsOf(query.get('kind') as EntryKind), other_kind: null });
    }),
    http.post('*/v1/eos/settlements/:id/entries', async ({ params, request }) => {
      const input = (await request.json()) as SettlementEntryInput;
      const note = input.note?.trim() || null;
      const wrong = entryProblem(input.amount, note);
      if (wrong) return wrong;
      return change(params.id, (settlement, hand) => {
        const before = replay(settlement, input.idempotency_key, (id) => hand.entries.some((one) => one.id === id && one.kind === input.kind && one.code === input.code && one.amount === input.amount && one.note === note));
        if (before) return before;
        if (hand.entries.length >= 50) return invalid('entries', 'TOO_MANY');
        const item = itemsOf(input.kind as EntryKind).find(({ code }) => code === input.code);
        if (!item) return invalid('code', 'NOT_FOUND');
        const entry: SettlementEntry = { id: uuid('b5000000', ++db.seq), kind: input.kind, code: item.code, name_ar: item.name_ar, name_en: item.name_en, amount: input.amount, note, payment_way: input.kind === 'ADDITION' ? (input.payment_way ?? 'IN_RUN') : null, request: null, version: 1, created_at: new Date().toISOString(), created_by: null, file_count: 0, unusable_file_count: 0 };
        hand.entries.push(entry);
        db.paymentKeys.set(input.idempotency_key, { record: entry.id, content: '' });
        return null;
      });
    }),
    http.post('*/v1/eos/settlements/:id/requests', async ({ params, request }) => {
      const { requests } = (await request.json()) as { requests: SettlementRequestInput[] };
      return change(params.id, (settlement, hand) => {
        const held = db.unpaid?.get(settlement.id);
        for (const { kind, request_id } of requests) {
          if (hand.entries.some((entry) => entry.request?.request_id === request_id)) continue;
          const trip = held?.trips.find(({ trip_id }) => trip_id === request_id);
          const ticket = held?.tickets.find(({ ticket_request_id }) => ticket_request_id === request_id);
          const code = trip ? 'ADD_READY_BUSINESS_TRIP' : 'ADD_READY_FLIGHT_TICKET';
          if (!trip && !ticket) return invalid(`requests.${request_id}`, 'NOT_FOUND');
          const [first_day, last_day] = trip ? [trip.first_day, trip.last_day] : [`${ticket!.year}-01-01`, `${ticket!.year}-12-31`];
          // The payout way of its item: a trip starts outside, as in `payroll::for_settlement`.
          hand.entries.push({ id: uuid('b5000000', ++db.seq), kind: 'ADDITION', code, name_ar: trip ? 'رحلة عمل' : 'تذكرة طيران', name_en: trip ? 'Business trip' : 'Flight ticket', amount: (trip ?? ticket)!.amount, note: null, payment_way: trip ? 'OUTSIDE_RUN' : 'IN_RUN', request: { kind, request_id, first_day, last_day }, version: 1, created_at: new Date().toISOString(), created_by: null, file_count: 0, unusable_file_count: 0 });
        }
        return null;
      });
    }),
    http.put('*/v1/eos/settlements/:id/entries/:entry', async ({ params, request }) => {
      const input = (await request.json()) as SettlementEntryUpdate;
      const note = input.note?.trim() || null;
      const wrong = entryProblem(input.amount, note);
      if (wrong) return wrong;
      return change(params.id, (_, hand) => {
        const entry = hand.entries.find(({ id }) => id === params.entry);
        if (!entry) return error(404, 'NOT_FOUND');
        if (entry.version !== input.expected_version) return conflict('expected_version', 'STALE_VERSION');
        if (entry.request && input.amount !== entry.amount) return conflict('amount', 'FROM_REQUEST');
        Object.assign(entry, { amount: input.amount, note, payment_way: input.payment_way ?? entry.payment_way, version: entry.version + 1 });
        return null;
      });
    }),
    http.delete('*/v1/eos/settlements/:id/entries/:entry', ({ params, request }) =>
      change(params.id, (settlement, hand) => {
        const entry = hand.entries.find(({ id }) => id === params.entry);
        if (!entry) return error(404, 'NOT_FOUND');
        if (String(entry.version) !== new URL(request.url).searchParams.get('expected_version')) return conflict('expected_version', 'STALE_VERSION');
        hand.entries.splice(hand.entries.indexOf(entry), 1);
        releaseMonths(db, settlement.id, entry.id);
        return null;
      }),
    ),
    http.put('*/v1/eos/settlements/:id/earlier-months/:month', async ({ params, request }) => {
      const settlement = find(String(params.id));
      const input = (await request.json()) as EarlierMonthAnswerInput;
      if (!settlement) return error(404, 'NOT_FOUND');
      if (own(settlement)) return refuseOwn();
      const wrong = answerMonth(db, settlement, String(params.month), input);
      if (wrong) return wrong.status === 400 ? invalid(wrong.field, wrong.code) : conflict(wrong.field, wrong.code);
      return HttpResponse.json(asRead(db, settlement));
    }),
    http.put('*/v1/eos/settlements/:id/attendance-differences/:difference', async ({ params, request }) => {
      const input = (await request.json()) as SettlementDifferenceInput;
      return change(params.id, (settlement) => {
        const wrong = chooseDifference(db, settlement, String(params.difference), input);
        return wrong ? (wrong.status === 400 ? invalid(wrong.field, wrong.code) : conflict(wrong.field, wrong.code)) : null;
      });
    }),
    http.put('*/v1/eos/settlements/:id/salary-months/:month', async ({ params, request }) => {
      const input = (await request.json()) as SalaryMonthInput;
      return change(params.id, (settlement) => {
        const wrong = decideSalary(db, settlement, String(params.month), input);
        return wrong ? (wrong.status === 400 ? invalid(wrong.field, wrong.code) : conflict(wrong.field, wrong.code)) : null;
      });
    }),
    http.post('*/v1/eos/settlements/:id/remarks', async ({ params, request }) => {
      const input = (await request.json()) as SettlementRemarkInput;
      const body = input.body.trim();
      const wrong = bodyWrong(body);
      if (wrong) return wrong;
      return change(params.id, (settlement, hand) => {
        const before = replay(settlement, input.idempotency_key, (id) => hand.remarks.some((one) => one.id === id && one.body === body));
        if (before) return before;
        if (hand.remarks.length >= 50) return invalid('remarks', 'TOO_MANY');
        const remark: SettlementRemark = { id: uuid('b6000000', ++db.seq), body, version: 1, created_at: new Date().toISOString(), created_by: null, file_count: 0, unusable_file_count: 0 };
        hand.remarks.push(remark);
        db.paymentKeys.set(input.idempotency_key, { record: remark.id, content: '' });
        return null;
      });
    }),
    http.put('*/v1/eos/settlements/:id/remarks/:remark', async ({ params, request }) => {
      const input = (await request.json()) as SettlementRemarkUpdate;
      const body = input.body.trim();
      const wrong = bodyWrong(body);
      if (wrong) return wrong;
      return change(params.id, (_, hand) => {
        const remark = hand.remarks.find(({ id }) => id === params.remark);
        if (!remark) return error(404, 'NOT_FOUND');
        if (remark.version !== input.expected_version) return conflict('expected_version', 'STALE_VERSION');
        Object.assign(remark, { body, version: remark.version + 1 });
        return null;
      });
    }),
    http.delete('*/v1/eos/settlements/:id/remarks/:remark', ({ params, request }) =>
      change(params.id, (_, hand) => {
        const remark = hand.remarks.find(({ id }) => id === params.remark);
        if (!remark) return error(404, 'NOT_FOUND');
        if (String(remark.version) !== new URL(request.url).searchParams.get('expected_version')) return conflict('expected_version', 'STALE_VERSION');
        hand.remarks.splice(hand.remarks.indexOf(remark), 1);
        return null;
      }),
    ),
    http.get('*/v1/eos/settlements/:id/amounts', ({ params }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      const edits = byHandOf(db, settlement.id).edits;
      return HttpResponse.json({ items: (['AWARD', 'LEAVE', 'COMPENSATION'] as const).flatMap((part) => edits.filter((edit) => edit.part === part)) });
    }),
    http.put('*/v1/eos/settlements/:id/amounts', async ({ params, request }) => {
      const input = (await request.json()) as SettlementAmountInput;
      const reason = input.reason.trim();
      if (input.part === 'COMPENSATION') return invalid('part', 'NOT_ALLOWED');
      if (input.amount != null && (input.amount < 0 || input.amount > 100_000_000_000)) return invalid('amount', 'OUT_OF_RANGE');
      if (size(reason) < 10 || size(reason) > 500) return invalid('reason', 'LENGTH');
      const part = input.part;
      return change(params.id, (settlement, hand) => {
        const today = compute(db, settlement, settlement.id);
        const [calculated, standing] = part === 'AWARD' ? [today.award_calculated, today.award_edit] : [today.leave_calculated, today.leave_edit];
        if (input.seen_calculated !== calculated) return conflict('seen_calculated', 'AMOUNTS_CHANGED');
        const amount = input.amount == null || input.amount === calculated ? null : input.amount;
        if (amount !== null && standing?.amount === amount && !standing.outdated && standing.reason === reason) return HttpResponse.json(asAnswered(db, settlement));
        if ((standing?.id ?? null) !== input.expected_edit_id) return conflict('expected_edit_id', 'STALE_VERSION');
        if (amount === null && !standing) return invalid('amount', 'NOTHING_TO_UNDO');
        if (amount !== null && amount < calculated && !input.accept_below_calculated) return conflict('amount', 'BELOW_CALCULATED');
        const row = { part, by: null, calculated };
        if (!hand.edits.some((edit) => edit.part === part)) hand.edits.push({ ...row, amount: calculated, is_calculated: true, reason: null, at: settlement.calculated_at });
        hand.edits.push({ ...row, amount: amount ?? calculated, is_calculated: amount === null, reason, at: new Date().toISOString() });
        return null;
      });
    }),
    http.post('*/v1/eos/settlements/:id/cancel', ({ params }) => {
      const settlement = find(String(params.id));
      if (!settlement) return error(404, 'NOT_FOUND');
      if (settlement.status !== 'DRAFT') return notDraft();
      if (own(settlement)) return refuseOwn();
      settlement.status = 'CANCELLED';
      releaseMonths(db, settlement.id, null);
      return HttpResponse.json(asAnswered(db, settlement));
    }),
  ];
}
