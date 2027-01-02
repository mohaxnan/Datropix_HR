import type { Schemas } from '@datropix/api-client';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import type { Loan, LoanInstallment } from '@/modules/loans/loanTypes';
import { MAX_INSTALLMENTS, NOTE_MAX, installmentPlan, requestedPlan } from '@/modules/loans/loansModel';
import { isEarlyPayment } from '@/modules/payroll/run/loans/loanPlan';
import { fileCounts } from './filesHandlers';
import { changeMonth, loanActor, refreshSkips } from './loanMonths';
import { SHARE_LIMIT_BP, WAGE, answerConsent, askConsent, bandOf, consentCheck, consentProblem, consentQuestion, heaviest, shareOf, stops } from './loansConsent';
import { chosenType, ofEntity, waysOf } from './loanTypeHandlers';
import { type LoansDb, loanUuid } from './loansHandlers';

/**
 * The rules of the loans backend (`crates/loans/src/{loans,lifecycle,changes,timeline}.rs`) that the
 * screens can meet, with the same refusal codes. The yearly postpone limit and the wage are the mock's
 * own constants; the server reads them from the policy and the contract.
 */

type Change = Schemas['LoanChangeRequest'];
type Event = Schemas['LoanTimelineEntry'];
type PlanInput = Schemas['ReschedulePlanInput'];
type Detail = { field: string; code: string };

const MAX_POSTPONES = 2;
const MAX_POSTPONE_AT_ONCE = 12;

/** A refusal of the server: status + details. */
export class Refusal extends Error {
  readonly status: number;
  readonly details: Detail[];
  constructor(status: number, details: Detail[]) {
    super('refused');
    this.status = status;
    this.details = details;
  }
}
const invalid = (field: string, code: string) => new Refusal(400, [{ field, code }]);
const conflict = (field: string, code: string) => new Refusal(409, [{ field, code }]);
const now = () => new Date().toISOString();

export const isFree = (item: LoanInstallment) => item.status === 'SCHEDULED' && !item.payroll_run_id;
export const sumOf = (items: ReadonlyArray<{ amount: number }>) => items.reduce((sum, item) => sum + item.amount, 0);

/** Steps somebody takes on the loan itself: the server names him, and nobody in the employee's own view. */
const STEPS: readonly Event['kind'][] = ['DISBURSED', 'DISBURSEMENT_CORRECTED', 'PAYOUT_SET_IN_RUN', 'PAYOUT_SET_OUTSIDE', 'PAYOUT_DUE_CHANGED', 'POSTPONED', 'RESCHEDULED', 'SETTLED_EARLY', 'CANCELLED', 'GUARANTORS_ADDED', 'DESCRIPTION_ADDED', 'FORGIVEN'];

export function record(db: LoansDb, loan: Loan, kind: Event['kind'], more: Partial<Event> = {}) {
  const entry: Event = { at: now(), kind, month: null, to_month: null, amount: null, count: null, reason: null, change_request_id: null, ...(STEPS.includes(kind) && loan.employee_id !== db.meEmployeeId ? { actor: loanActor(db) } : {}), ...more };
  db.events.set(loan.id, [...(db.events.get(loan.id) ?? []), entry]);
}

const STAGES = { PENDING: 'AWAITING_APPROVAL', COMPLETED: 'REPAID', REJECTED: 'REJECTED', CANCELLED: 'CANCELLED' } as const;

const needsConsent = (db: LoansDb, loan: Loan) => {
  const problem = consentProblem(db, loan);
  if (problem) throw conflict(problem.field, problem.code);
};

/** The eligibility line and the schedule of a request; waiting loans count too, because all of them may run. */
export function previewLoan(db: LoansDb, employeeId: string, input: Schemas['LoanInput']): Schemas['LoanPreview'] {
  const open = db.loans.filter((one) => one.employee_id === employeeId && (one.status === 'PENDING' || one.status === 'ACTIVE'));
  const plan = requestedPlan(input);
  const share = shareOf(heaviest(plan, open).together);
  const largest = Math.ceil((Math.max(...plan.map((item) => item.amount)) * 10_000) / WAGE);
  let left = input.principal;
  const payout = payoutChoice(db, { ...input, employee_id: employeeId });
  return {
    ...(payout ? { payout } : {}),
    eligible: true,
    checks: [{ code: 'INSTALLMENT_SHARE', outcome: share > SHARE_LIMIT_BP ? 'WARN' : 'PASS', actual: share, limit: SHARE_LIMIT_BP, band: bandOf(share) }],
    schedule: plan.map((item) => ({ ...item, balance_after: (left -= item.amount) })),
    installment_share_bp: largest,
    installment_share_band: bandOf(largest),
    consent_required: share > SHARE_LIMIT_BP,
    other_active: open.map((one) => ({
      id: one.id,
      kind: one.kind,
      loan_type: one.loan_type,
      stage: one.stage,
      outstanding: one.outstanding,
      monthly_amount: one.installments.find((item) => item.status === 'SCHEDULED')?.amount ?? 0,
    })),
  };
}

/** What a month takes, and the first and last of them: as `monthly_amount` of the contract. */
function ofMonths(loan: Loan): Pick<Loan, 'monthly_amount' | 'first_deduction_month' | 'last_deduction_month'> {
  const rows = loan.installments.filter((item) => item.state !== 'RESCHEDULED' && !isEarlyPayment(item, loan.installments));
  const open = rows.filter((item) => item.status === 'SCHEDULED');
  // A forgiven month only when nothing was repaid.
  const taken = rows.filter((item) => item.status !== 'FORGIVEN');
  const span = taken.length > 0 ? taken : rows;
  const counts = new Map<number, number>();
  for (const { amount } of open.length > 0 ? open : span) counts.set(amount, (counts.get(amount) ?? 0) + 1);
  return {
    monthly_amount: [...counts].sort((a, b) => b[1] - a[1] || b[0] - a[0])[0]?.[0] ?? null,
    first_deduction_month: span[0]?.due_month ?? null,
    last_deduction_month: span.at(-1)?.due_month ?? null,
  };
}

/** Everything the server derives on a read: stage, states, balances, the next installment, the order. */
export function refresh(db: LoansDb, loan: Loan, via: Loan['completed_via'] = 'PAYROLL') {
  if (loan.status === 'ACTIVE' && loan.disbursement && !loan.installments.some((item) => item.status === 'SCHEDULED')) {
    Object.assign(loan, { status: 'COMPLETED', completed_via: loan.installments.some((item) => item.status === 'FORGIVEN') ? 'FORGIVEN' : via, completed_at: now() });
    record(db, loan, 'COMPLETED');
  }
  loan.payout_ways = waysOf(db, loan);
  loan.stage = loan.status === 'ACTIVE' ? (loan.disbursement ? 'REPAYING' : 'AWAITING_PAYOUT') : loan.completed_via === 'FORGIVEN' ? 'FORGIVEN' : STAGES[loan.status];
  const current = monthOf(db.today);
  for (const item of loan.installments) {
    if (item.status === 'DEDUCTED') item.state = 'DEDUCTED';
    if (item.status !== 'SCHEDULED') continue;
    if (item.payroll_run_id) item.state = 'IN_RUN';
    else if (loan.stage === 'REPAYING' && item.due_month < current) item.state = 'CARRIED';
    else item.state = item.postponed_from_month ? 'POSTPONED' : 'SCHEDULED';
  }
  loan.installments.sort((a, b) => a.due_month.localeCompare(b.due_month) || a.seq - b.seq);
  const open = loan.status === 'ACTIVE' ? loan.installments.filter((item) => item.status === 'SCHEDULED') : [];
  loan.repaid = sumOf(loan.installments.filter((item) => item.status === 'DEDUCTED' || item.status === 'SETTLED'));
  loan.forgiven = sumOf(loan.installments.filter((item) => item.status === 'FORGIVEN'));
  const unpaid = loan.stage === 'AWAITING_PAYOUT';
  loan.outstanding = unpaid ? 0 : sumOf(open);
  if (unpaid) loan.awaiting_payout_amount = sumOf(open);
  else delete loan.awaiting_payout_amount;
  loan.open_after_forgiving = loan.forgiven > 0 ? loan.outstanding : null;
  loan.in_payroll = sumOf(open.filter((item) => item.payroll_run_id));
  refreshSkips(db, loan);
  Object.assign(loan, ofMonths(loan));
  loan.next_installment = open[0] ? { due_month: open[0].due_month, amount: open[0].amount } : null;
}

function firstOpenMonth(db: LoansDb, from: string): string {
  let month = from;
  while (db.lockedMonths.has(month)) month = shiftMonth(month, 1);
  return month;
}

function notOwn(db: LoansDb, loan: Loan) {
  if (loan.employee_id === db.meEmployeeId) throw invalid('loan_id', 'OWN_LOAN');
}

function repaying(loan: Loan) {
  if (loan.stage === 'AWAITING_PAYOUT') throw conflict('status', 'NOT_DISBURSED');
  if (loan.stage !== 'REPAYING') throw conflict('status', 'NOT_ACTIVE');
}

function sameVersion(loan: Loan, seen: number) {
  if (loan.schedule_version !== seen) throw conflict('schedule_version', 'STALE');
}

function checkReason(reason: string | null | undefined): string {
  const text = (reason ?? '').trim();
  if (text.length < 10 || text.length > 300) throw invalid('reason', 'LENGTH');
  return text;
}

function checkPayment(db: LoansDb, input: Schemas['DisburseInput'], notBefore: string | null) {
  const details: Detail[] = [];
  if (input.paid_on > db.today) details.push({ field: 'paid_on', code: 'IN_THE_FUTURE' });
  else if (notBefore && input.paid_on < notBefore) details.push({ field: 'paid_on', code: 'BEFORE_APPROVAL' });
  const reference = input.reference?.trim() || null;
  if (reference && reference.length > 60) details.push({ field: 'reference', code: 'TOO_LONG' });
  else if (!reference && input.method === 'BANK_TRANSFER') details.push({ field: 'reference', code: 'REQUIRED' });
  if ((input.note ?? '').trim().length > 300) details.push({ field: 'note', code: 'TOO_LONG' });
  if (details.length > 0) throw new Refusal(400, details);
  return { reference, note: input.note?.trim() || null };
}

/** The payment is recorded once; a schedule whose first month passed or is locked moves by whole months. */
function disburse(db: LoansDb, loan: Loan, input: Schemas['DisburseInput']) {
  notOwn(db, loan);
  if (loan.stage !== 'AWAITING_PAYOUT') throw conflict('status', loan.disbursement ? 'ALREADY_DISBURSED' : 'NOT_APPROVED');
  if (loan.payout_way === 'IN_RUN') throw conflict('status', 'PAID_IN_RUN');
  const { reference, note } = checkPayment(db, input, loan.decided_at?.slice(0, 10) ?? null);
  loan.disbursement = { paid_on: input.paid_on, method: input.method, reference, note, recorded_at: now() };
  record(db, loan, 'DISBURSED', { amount: loan.principal });
  shiftTo(db, loan, firstOpenMonth(db, monthOf(input.paid_on)));
}

/** A schedule that starts before `target` moves by whole months. */
function shiftTo(db: LoansDb, loan: Loan, target: string) {
  const free = loan.installments.filter(isFree);
  const from = free[0]?.due_month;
  if (!from || from >= target) return;
  let months = 0;
  while (shiftMonth(from, months) < target) months += 1;
  for (const item of free) item.due_month = shiftMonth(item.due_month, months);
  loan.schedule_version += 1;
  record(db, loan, 'SHIFTED', { month: from, to_month: target, count: months });
}

/** As `run_payout.rs`: an open run lets the loan go and asks for a new calculation, one that was sent does not. */
function letGo(db: LoansDb, loan: Loan) {
  if (!loan.payout_run_id) return;
  if (db.runs?.closed(loan.payout_run_id)) throw conflict('status', 'IN_PAYROLL');
  if (db.runs?.bankFile?.(loan.payout_run_id)) throw conflict('status', 'BANK_FILE_EXPORTED');
  db.runs?.recalculate(new Set([loan.payout_run_id]));
  loan.payout_run_id = null;
}

/** Two years before or after today. */
const isNear = (db: LoansDb, day: string) => Math.abs(Date.parse(day) - Date.parse(db.today)) <= 731 * 86_400_000;

/** What the sender of a request may say about its payout (`run_payout::start_of`): nothing about his own. */
function payoutChoice(db: LoansDb, input: Schemas['LoanInput']): Schemas['LoanPayoutChoice'] | null {
  const type = chosenType(db, input);
  const person = db.people.employees.find(({ id }) => id === input.employee_id);
  if (!type || !person || person.id === db.meEmployeeId || db.decidesPayout === false) return null;
  const { payout_ways, default_payout } = ofEntity(db, type, person.legal_entity_id);
  return { payout_ways, default_payout };
}

/** Why the payout of a request is not taken; only the request itself, not its preview, misses a due date. */
export function payoutProblem(db: LoansDb, input: Schemas['LoanInput'], sending = false): Refusal | null {
  const { payout_way: way, payout_due_on: due } = input;
  const choice = payoutChoice(db, input);
  if (!choice && db.decidesPayout === false && (way || due)) return new Refusal(403, []);
  if (!choice) return way ? invalid('payout_way', 'OWN_LOAN') : due ? invalid('payout_due_on', 'OWN_LOAN') : null;
  if (way && !choice.payout_ways.includes(way)) return invalid('payout_way', 'NOT_ALLOWED');
  if (due && (way ?? choice.default_payout) === 'IN_RUN') return invalid('payout_due_on', 'NOT_ALLOWED');
  if (due && !isNear(db, due)) return invalid('payout_due_on', 'OUT_OF_RANGE');
  return sending && way === 'OUTSIDE' && !due ? invalid('payout_due_on', 'REQUIRED') : null;
}

function setPayoutWay(db: LoansDb, loan: Loan, { payout_way: way, payout_due_on: due }: Schemas['LoanPayoutWayInput']) {
  notOwn(db, loan);
  if (loan.stage !== 'AWAITING_APPROVAL' && loan.stage !== 'AWAITING_PAYOUT') throw conflict('status', 'NOT_AWAITING_PAYOUT');
  if (due && way === 'IN_RUN') throw invalid('payout_due_on', 'NOT_ALLOWED');
  if (due && !isNear(db, due)) throw invalid('payout_due_on', 'OUT_OF_RANGE');
  if (way !== loan.payout_way && !waysOf(db, loan).includes(way)) throw invalid('payout_way', 'NOT_ALLOWED');
  const was = loan.payout_due_on ?? null;
  const next = way === 'IN_RUN' ? null : due === undefined ? was : due;
  const moved = () => {
    loan.payout_due_on = next;
    if (next !== was) record(db, loan, 'PAYOUT_DUE_CHANGED', { ...(was ? { due_before: was } : {}), ...(next ? { due_after: next } : {}) });
  };
  if (way === loan.payout_way) return moved();
  letGo(db, loan);
  loan.payout_way = way;
  record(db, loan, way === 'IN_RUN' ? 'PAYOUT_SET_IN_RUN' : 'PAYOUT_SET_OUTSIDE');
  moved();
}

/** He leaves: his unpaid loans come off the open runs and are paid by hand; one that a sent run carries stays (`leaves`). */
export function leaves(db: LoansDb, employeeId: string) {
  for (const loan of db.loans) {
    if (loan.employee_id !== employeeId || loan.disbursement || loan.payout_way !== 'IN_RUN' || !['PENDING', 'ACTIVE'].includes(loan.status)) continue;
    if (loan.payout_run_id && (db.runs?.closed(loan.payout_run_id) || db.runs?.bankFile?.(loan.payout_run_id))) continue;
    letGo(db, loan);
    loan.payout_way = 'OUTSIDE';
    record(db, loan, 'PAYOUT_SET_OUTSIDE');
  }
}

/** A payslip that is not paid yet pays him a loan. */
export const onUnpaidPayslip = (db: LoansDb, employeeId: string) => db.loans.some((loan) => loan.employee_id === employeeId && loan.status === 'ACTIVE' && loan.payout_run_id && !loan.disbursement);

/** The payment of the salary that carries the loan is recorded: it is paid out and runs from the month after that run on. */
export function paidWithRun(db: LoansDb, loan: Loan, month: string, payment: Pick<Schemas['DisburseInput'], 'paid_on' | 'method' | 'reference'>) {
  loan.disbursement = { paid_on: payment.paid_on, method: payment.method, reference: payment.reference ?? null, note: null, recorded_at: now() };
  record(db, loan, 'DISBURSED', { amount: loan.principal });
  const after = shiftMonth(month, 1);
  const paidIn = monthOf(payment.paid_on);
  shiftTo(db, loan, firstOpenMonth(db, after > paidIn ? after : paidIn));
  refresh(db, loan);
}

/** That payment is taken back: the loan waits for it again, on the same payslip. */
export function unpaidWithRun(db: LoansDb, loan: Loan, month: string) {
  for (const item of loan.installments) if (item.status === 'SCHEDULED') item.payroll_run_id = null;
  loan.disbursement = null;
  record(db, loan, 'PAYOUT_UNDONE', { month, amount: loan.principal });
  refresh(db, loan);
}

/** A correction is a record of its own: the valid values change, the first entry and the schedule do not. */
function correct(db: LoansDb, loan: Loan, input: Schemas['CorrectDisbursementInput']) {
  const reason = checkReason(input.reason);
  notOwn(db, loan);
  const paid = loan.disbursement;
  if (!paid) throw conflict('status', 'NOT_DISBURSED');
  if (loan.payout_way === 'IN_RUN') throw conflict('status', 'PAID_IN_RUN');
  const before = paid.corrections ?? [];
  if (input.corrections_seen !== before.length) throw conflict('corrections_seen', 'STALE');
  const { reference } = checkPayment(db, input, loan.decided_at?.slice(0, 10) ?? null);
  if (input.paid_on === paid.paid_on && input.method === paid.method && reference === paid.reference) throw invalid('paid_on', 'NOTHING_CHANGED');
  const entry = { paid_on: input.paid_on, method: input.method, reference };
  loan.disbursement = {
    ...paid,
    ...entry,
    first_entry: paid.first_entry ?? { paid_on: paid.paid_on, method: paid.method, reference: paid.reference },
    corrections: [...before, { ...entry, reason, corrected_at: now() }],
  };
  record(db, loan, 'DISBURSEMENT_CORRECTED', { reason });
}

/** An approved early payment nobody paid: closed by HR (NOT_PAID) or taken back by its employee (WITHDRAWN). */
function endUnpaid(db: LoansDb, loan: Loan, requestId: string, outcome: 'NOT_PAID' | 'WITHDRAWN', reason: string | null): Change {
  if (outcome === 'NOT_PAID') notOwn(db, loan);
  else if (loan.employee_id !== db.meEmployeeId) throw new Refusal(403, []);
  const change = db.changes.find((candidate) => candidate.id === requestId && candidate.loan_id === loan.id);
  if (!change) throw new Refusal(404, []);
  if (change.kind !== 'SETTLE' || change.status !== 'APPROVED') throw conflict('status', 'NOT_OPEN');
  Object.assign(change, { status: 'NOT_APPLIED', outcome_code: outcome, closed_at: now(), ...(reason ? { close_reason: reason } : {}) });
  record(db, loan, 'CHANGE_CLOSED', { reason, change_request_id: change.id });
  return change;
}

function cancel(db: LoansDb, loan: Loan, input: Schemas['CancelLoanInput']) {
  notOwn(db, loan);
  const reason = checkReason(input.reason);
  if (loan.stage !== 'AWAITING_PAYOUT') throw conflict('status', 'NOT_AWAITING_PAYOUT');
  letGo(db, loan);
  loan.status = 'CANCELLED';
  for (const item of loan.installments) Object.assign(item, { status: 'CANCELLED', state: 'CANCELLED' });
  record(db, loan, 'CANCELLED', { reason });
}

function freeRows(loan: Loan, seqs: readonly number[]): LoanInstallment[] {
  return seqs.map((seq) => {
    const row = loan.installments.find((item) => item.seq === seq);
    if (!row) throw invalid('installment_seqs', 'UNKNOWN');
    if (row.status !== 'SCHEDULED') throw invalid('installment_seqs', 'NOT_OPEN');
    if (row.payroll_run_id) throw conflict('installment_seqs', 'IN_PAYROLL');
    return row;
  });
}

function postpone(db: LoansDb, loan: Loan, seqs: readonly number[], reason: string | null, changeId: string | null) {
  if (seqs.length === 0 || seqs.length > MAX_POSTPONE_AT_ONCE || new Set(seqs).size !== seqs.length) throw invalid('installment_seqs', 'INVALID_VALUE');
  const rows = freeRows(loan, [...seqs].sort((a, b) => a - b));
  const used = (db.events.get(loan.id) ?? []).filter((event) => event.kind === 'POSTPONED').length;
  if (used + rows.length > MAX_POSTPONES) throw conflict('installment_seqs', 'POSTPONE_LIMIT');
  const months = loan.installments.filter((item) => item.status !== 'CANCELLED').map((item) => item.due_month);
  let next = shiftMonth(months.sort().at(-1)!, 1);
  for (const row of rows) {
    const to = firstOpenMonth(db, next);
    record(db, loan, 'POSTPONED', { month: row.due_month, to_month: to, count: 1, reason, change_request_id: changeId });
    row.postponed_from_month ??= row.due_month;
    row.due_month = to;
    next = shiftMonth(to, 1);
  }
  loan.schedule_version += 1;
}

/** The new amounts of the free balance, by number of installments or by monthly amount. */
function plannedAmounts(free: number, input: PlanInput): number[] {
  const { installment_count: count, monthly_amount: monthly } = input;
  if ((typeof count === 'number') === (typeof monthly === 'number')) throw invalid('installment_count', 'ONE_OF');
  if (typeof count === 'number') {
    if (count < 1 || count > MAX_INSTALLMENTS) throw invalid('installment_count', 'ABOVE_MAX');
    if (count > free) throw invalid('installment_count', 'TOO_MANY_FOR_PRINCIPAL');
    return installmentPlan(free, count, input.from_month).map((item) => item.amount);
  }
  if (monthly! < 1 || Math.ceil(free / monthly!) > MAX_INSTALLMENTS) throw invalid('monthly_amount', 'TOO_SMALL');
  const amounts: number[] = [];
  for (let left = free; left > 0; left -= monthly!) amounts.push(Math.min(monthly!, left));
  return amounts;
}

function planReschedule(db: LoansDb, loan: Loan, input: PlanInput): Schemas['ReschedulePreview'] {
  const before = loan.installments.filter(isFree);
  const free = sumOf(before);
  if (free === 0) throw conflict('status', 'NOTHING_TO_RESCHEDULE');
  if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(input.from_month)) throw invalid('from_month', 'INVALID_FORMAT');
  if (input.from_month < monthOf(db.today)) throw invalid('from_month', 'IN_THE_PAST');
  if (db.lockedMonths.has(input.from_month)) throw invalid('from_month', 'LOCKED_MONTH');
  const amounts = plannedAmounts(free, input);
  let left = free;
  const after = amounts.map((amount, index) => {
    left -= amount;
    return { seq: index + 1, due_month: shiftMonth(input.from_month, index), amount, balance_after: left };
  });
  const held = loan.installments.filter((item) => item.status === 'SCHEDULED' && item.payroll_run_id);
  const [current, then] = [consentCheck(db, loan), consentCheck(db, loan, [...after, ...held] as LoanInstallment[])!];
  const share = then.share_bp!;
  const checks: Schemas['EligibilityCheck'][] = [
    { code: 'INSTALLMENT_SHARE', outcome: share > SHARE_LIMIT_BP ? 'WARN' : 'PASS', actual: share, limit: SHARE_LIMIT_BP, band: bandOf(share) },
  ];
  const end = db.people.employees.find((employee) => employee.id === loan.employee_id)?.end_date;
  if (end) checks.push({ code: 'EXIT_DATE', outcome: after.at(-1)!.due_month > monthOf(end) ? 'FAIL' : 'PASS', actual: null, limit: null, band: null });
  const consent_missing = stops(then) && (then.together ?? 0) > (current?.together ?? 0);
  return { free_balance: free, before, after, checks, ok: checks.every((check) => check.outcome !== 'FAIL'), consent_missing };
}

/** Cancels the free installments and appends the new ones as the next schedule version. */
function replaceFree(loan: Loan, planned: ReadonlyArray<{ due_month: string; amount: number }>, settled?: { amount: number; due_month: string }) {
  for (const item of loan.installments.filter(isFree)) Object.assign(item, { status: 'CANCELLED', state: 'RESCHEDULED', closed_at: now() });
  const version = ++loan.schedule_version;
  let seq = Math.max(...loan.installments.map((item) => item.seq));
  const row = (item: { due_month: string; amount: number }): LoanInstallment => ({
    seq: ++seq,
    due_month: item.due_month,
    amount: item.amount,
    status: 'SCHEDULED',
    state: 'SCHEDULED',
    payroll_run_id: null,
    closed_at: null,
    postponed_from_month: null,
    schedule_version: version,
  });
  if (settled) loan.installments.push({ ...row(settled), status: 'SETTLED', state: 'SETTLED_EARLY', closed_at: now() });
  for (const item of planned) loan.installments.push(row(item));
}

function reschedule(db: LoansDb, loan: Loan, input: PlanInput, reason: string | null, changeId: string | null) {
  const plan = planReschedule(db, loan, input);
  if (!plan.ok) throw conflict('from_month', 'AFTER_EXIT');
  if (plan.consent_missing && !changeId) throw conflict('consent', 'CONSENT_REQUIRED');
  // His own request for this plan is his consent to its installments.
  if (changeId) db.consents.set(loan.id, Math.max(...plan.after.map((item) => item.amount)));
  const month = plan.before[0]?.due_month ?? null;
  const installment_before = loan.monthly_amount;
  replaceFree(loan, plan.after);
  record(db, loan, 'RESCHEDULED', {
    month,
    to_month: plan.after[0]?.due_month ?? null,
    amount: plan.free_balance,
    count: plan.after.length,
    installment_before,
    installment_after: plan.after[0]?.amount ?? null,
    reason,
    change_request_id: changeId,
  });
}

/** The same payment once; the version of the schedule is not part of it. */
function settleOnce(db: LoansDb, loan: Loan, body: Schemas['SettleInput'] | null) {
  if (!body?.idempotency_key) return settle(db, loan, body);
  const key = body.idempotency_key;
  const content = JSON.stringify({ ...body, idempotency_key: null, schedule_version: null });
  const before = db.sent.get(key);
  if (before && (before.content !== content || before.loan !== loan.id)) throw new Refusal(409, [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
  if (before?.payment) return { ...before.payment, left_in_payroll: loan.in_payroll, loan, repeated: true };
  const answer = settle(db, loan, body);
  db.sent.set(key, { content, loan: loan.id, payment: { payment_id: answer.payment_id!, settled_amount: answer.settled_amount } });
  return answer;
}

/** As `forgive.rs`: all that is open and that no run keeps; a run that is only calculated lets its installment go. */
function forgive(db: LoansDb, loan: Loan, input: Schemas['ForgiveInput']): Schemas['LoanForgiving'] {
  notOwn(db, loan);
  const reason = checkReason(input.reason);
  const key = input.idempotency_key;
  const before = key ? db.sent.get(key) : undefined;
  if (before && (before.content !== reason || before.loan !== loan.id)) throw conflict('idempotency_key', 'KEY_REUSED');
  if (before) return { forgiven_amount: before.forgiven!, left_in_payroll: loan.in_payroll, loan, repeated: true };
  repaying(loan);
  sameVersion(loan, input.schedule_version);
  if (db.changes.some((change) => change.loan_id === loan.id && change.kind === 'SETTLE' && change.status === 'APPROVED')) throw conflict('change_request_id', 'APPROVED_REQUEST_OPEN');
  // A run that this mock does not know (`holdInRun`) was sent.
  const keeps = (run: string) => !db.runs || db.runs.closed(run) || Boolean(db.runs.bankFile?.(run));
  const rows = loan.installments.filter((item) => item.status === 'SCHEDULED' && !(item.payroll_run_id && keeps(item.payroll_run_id)));
  if (rows.length === 0) throw conflict('status', 'NOTHING_TO_FORGIVE');
  const forgiven_amount = sumOf(rows);
  db.runs?.recalculate(new Set(rows.flatMap((item) => item.payroll_run_id ?? [])));
  for (const item of rows) Object.assign(item, { status: 'FORGIVEN', state: 'FORGIVEN', payroll_run_id: null, closed_at: now() });
  loan.schedule_version += 1;
  record(db, loan, 'FORGIVEN', { month: rows[0]!.due_month, to_month: rows.at(-1)!.due_month, amount: forgiven_amount, count: rows.length, reason });
  refresh(db, loan);
  if (key) db.sent.set(key, { content: reason, loan: loan.id, forgiven: forgiven_amount });
  return { forgiven_amount, left_in_payroll: loan.in_payroll, loan };
}

function settle(db: LoansDb, loan: Loan, input: Schemas['SettleInput'] | null): Schemas['EarlySettlement'] {
  notOwn(db, loan);
  repaying(loan);
  const rows = loan.installments.filter(isFree);
  const free = sumOf(rows);
  if (free === 0) throw conflict('status', 'NOTHING_TO_SETTLE');
  const waiting = db.changes.some((change) => change.loan_id === loan.id && change.kind === 'SETTLE' && change.status === 'APPROVED');
  if (waiting && !input?.change_request_id) throw conflict('change_request_id', 'APPROVED_REQUEST_OPEN');
  let amount = free;
  if (input) {
    checkPayment(db, input, null);
    sameVersion(loan, input.schedule_version);
    amount = input.amount ?? free;
    if (amount > free) throw invalid('amount', 'ABOVE_FREE_BALANCE');
    if (amount < free && amount < Math.min(...rows.map((row) => row.amount))) throw invalid('amount', 'BELOW_ONE_INSTALLMENT');
    if (input.change_request_id) {
      const request = db.changes.find((change) => change.id === input.change_request_id && change.loan_id === loan.id);
      if (request?.kind !== 'SETTLE' || request.status !== 'APPROVED') throw conflict('change_request_id', 'NOT_APPROVED');
      request.status = 'APPLIED';
    }
  }
  if (amount === free) {
    for (const item of rows) Object.assign(item, { status: 'SETTLED', state: 'SETTLED_EARLY', closed_at: now() });
    loan.schedule_version += 1;
  } else {
    const rest = free - amount;
    const due_month = rows[0]!.due_month;
    const monthly = input?.effect === 'SMALLER_INSTALLMENTS' ? Math.ceil(rest / rows.length) : rows[0]!.amount;
    const planned: Array<{ due_month: string; amount: number }> = [];
    for (let left = rest; left > 0; left -= monthly) planned.push({ due_month: shiftMonth(due_month, planned.length), amount: Math.min(monthly, left) });
    replaceFree(loan, planned, { amount, due_month });
  }
  const installment_before = loan.monthly_amount;
  Object.assign(loan, ofMonths(loan));
  const open = loan.installments.some((item) => item.status === 'SCHEDULED');
  record(db, loan, 'SETTLED_EARLY', { amount, installment_before, installment_after: open ? loan.monthly_amount : null, change_request_id: input?.change_request_id ?? null });
  refresh(db, loan, 'EARLY_SETTLEMENT');
  const payment_id = input ? loanUuid('a4000000', ++db.seq) : null;
  if (input && payment_id) {
    const settlement: Schemas['LoanSettlement'] = { id: payment_id, amount, paid_on: input.paid_on, method: input.method, reference: input.reference ?? null, effect: amount === free ? null : (input.effect ?? 'FEWER_INSTALLMENTS'), note: input.note ?? null, recorded_at: now(), recorded_by: loanActor(db), file_count: 0, unusable_file_count: 0 };
    db.settlements.set(loan.id, [...(db.settlements.get(loan.id) ?? []), settlement]);
  }
  return { settled_amount: amount, left_in_payroll: loan.in_payroll, payment_id, loan };
}

function requestChange(db: LoansDb, loan: Loan, input: Schemas['LoanChangeInput']): Change {
  if ((input.reason ?? '').trim().length > 300) throw invalid('reason', 'TOO_LONG');
  if (loan.employee_id !== db.meEmployeeId) throw new Refusal(403, []);
  if (loan.stage !== 'REPAYING') throw conflict('status', 'NOT_REPAYING');
  if (input.kind === 'POSTPONE') {
    if (!input.installment_seqs?.length) throw invalid('installment_seqs', 'REQUIRED');
    freeRows(loan, input.installment_seqs);
  } else if (input.kind === 'RESCHEDULE') {
    if (!input.from_month) throw invalid('from_month', 'REQUIRED');
    planReschedule(db, loan, { from_month: input.from_month, installment_count: input.installment_count, monthly_amount: input.monthly_amount });
  } else {
    const free = sumOf(loan.installments.filter(isFree));
    if (typeof input.amount === 'number' && (input.amount < 1 || input.amount > free)) throw invalid('amount', 'ABOVE_FREE_BALANCE');
    if (input.intended_on && input.intended_on < db.today) throw invalid('intended_on', 'IN_THE_PAST');
  }
  const isOpen = (change: Change) => change.status === 'PENDING' || (input.kind === 'SETTLE' && change.kind === 'SETTLE' && change.status === 'APPROVED');
  if (db.changes.some((change) => change.loan_id === loan.id && isOpen(change))) throw conflict('loan_id', 'PENDING_REQUEST');
  const n = ++db.seq;
  const change: Change = {
    id: loanUuid('a2000000', n),
    loan_id: loan.id,
    kind: input.kind,
    status: 'PENDING',
    outcome_code: null,
    installment_seqs: input.installment_seqs ?? [],
    installment_count: input.installment_count ?? null,
    monthly_amount: input.monthly_amount ?? null,
    from_month: input.from_month ?? null,
    amount: input.amount ?? null,
    effect: input.effect ?? null,
    intended_on: input.intended_on ?? null,
    reason: input.reason?.trim() || null,
    approval_request_id: loanUuid('a3000000', n),
    created_at: now(),
    decided_at: null,
  };
  db.changes.unshift(change);
  record(db, loan, 'CHANGE_REQUESTED', { change_request_id: change.id });
  return change;
}

function applyChange(db: LoansDb, loan: Loan, change: Change): Change['status'] {
  if (change.kind === 'SETTLE') {
    const events = db.events.get(loan.id) ?? [];
    const sent = events.findIndex((event) => event.change_request_id === change.id);
    if (events.slice(sent + 1).some((event) => event.kind === 'SETTLED_EARLY')) throw conflict('status', 'PAID_MEANWHILE');
  }
  if (loan.stage !== 'REPAYING') throw conflict('status', 'NOT_REPAYING');
  if (change.kind === 'SETTLE') return 'APPROVED';
  if (change.kind === 'POSTPONE') postpone(db, loan, change.installment_seqs, change.reason, change.id);
  else {
    const plan = { from_month: change.from_month!, installment_count: change.installment_count, monthly_amount: change.monthly_amount };
    reschedule(db, loan, plan, change.reason, change.id);
  }
  return 'APPLIED';
}

/** The approvals decision of a change request: applied by the same rules, or the reason it could not be. */
export function decideChange(db: LoansDb, changeId: string, approved: boolean): void {
  const change = db.changes.find((candidate) => candidate.id === changeId && candidate.status === 'PENDING');
  const loan = db.loans.find((candidate) => candidate.id === change?.loan_id);
  if (!change || !loan) return;
  change.decided_at = now();
  try {
    change.status = approved ? applyChange(db, loan, change) : 'REJECTED';
  } catch (refused) {
    if (!(refused instanceof Refusal)) throw refused;
    Object.assign(change, { status: 'NOT_APPLIED', outcome_code: refused.details[0]?.code ?? null });
  }
  record(db, loan, 'CHANGE_DECIDED', { change_request_id: change.id });
  refresh(db, loan);
}

/** A direct change by HR: never one's own loan, a reason, a repaying loan, the schedule he saw. */
function direct(db: LoansDb, loan: Loan, input: { reason: string; schedule_version: number }): string {
  notOwn(db, loan);
  const reason = checkReason(input.reason);
  repaying(loan);
  sameVersion(loan, input.schedule_version);
  return reason;
}

/** More guarantors or description: nothing that stands is changed. */
function addWords(db: LoansDb, loan: Loan, input: Schemas['LoanAdditionInput']) {
  notOwn(db, loan);
  const words = [['guarantor_names', 'GUARANTORS', 'GUARANTORS_ADDED'], ['note', 'DESCRIPTION', 'DESCRIPTION_ADDED']] as const;
  const given = words.flatMap(([key, field, kind]) => (input[key]?.trim() ? [{ key, field, kind, text: input[key].trim() }] : []));
  if (given.length === 0) throw invalid('guarantor_names', 'REQUIRED');
  for (const { key, text } of given) if (text.length > NOTE_MAX) throw invalid(key, 'TOO_LONG');
  if (loan.status !== 'PENDING' && loan.status !== 'ACTIVE') throw conflict('loan_id', 'LOAN_CLOSED');
  for (const { key, field, text } of given) if (loan.additions?.some((one) => one.field === field && one.text === text)) throw conflict(key, 'ALREADY_ADDED');
  for (const { field, kind, text } of given) {
    loan.additions = [...(loan.additions ?? []), { id: loanUuid('a5000000', ++db.seq), field, text, added_at: now(), added_by: loanActor(db) }];
    record(db, loan, kind, { text });
  }
}

/** One call on one loan: the answer body, or a `Refusal`. */
export function actOnLoan(db: LoansDb, loan: Loan, call: string, body: unknown, requestId: string): object {
  refresh(db, loan);
  switch (call) {
    case 'post /disburse':
      needsConsent(db, loan);
      disburse(db, loan, body as Schemas['DisburseInput']);
      break;
    case 'post /disbursement/corrections':
      correct(db, loan, body as Schemas['CorrectDisbursementInput']);
      break;
    case 'post /change-requests/:requestId/close':
      return endUnpaid(db, loan, requestId, 'NOT_PAID', checkReason((body as Schemas['CloseLoanChangeInput']).reason));
    case 'post /change-requests/:requestId/withdraw':
      return endUnpaid(db, loan, requestId, 'WITHDRAWN', (body as Schemas['WithdrawLoanChangeInput']).reason?.trim() || null);
    case 'post /payout-way':
      setPayoutWay(db, loan, body as Schemas['LoanPayoutWayInput']);
      break;
    case 'post /cancel':
      cancel(db, loan, body as Schemas['CancelLoanInput']);
      break;
    case 'post /postpone': {
      const input = body as Schemas['PostponeInput'];
      postpone(db, loan, input.installment_seqs, direct(db, loan, input), null);
      break;
    }
    case 'post /reschedule': {
      const input = body as Schemas['RescheduleInput'];
      reschedule(db, loan, input, direct(db, loan, input), null);
      break;
    }
    case 'post /reschedule/preview':
      repaying(loan);
      return planReschedule(db, loan, body as PlanInput);
    case 'post /settle':
      return settleOnce(db, loan, body as Schemas['SettleInput'] | null);
    case 'post /forgive':
      return forgive(db, loan, body as Schemas['ForgiveInput']);
    case 'get /change-requests':
      return { items: db.changes.filter((change) => change.loan_id === loan.id) };
    case 'post /change-requests':
      return requestChange(db, loan, body as Schemas['LoanChangeInput']);
    case 'get /consent':
      return consentQuestion(db, loan);
    case 'post /consent':
      return answerConsent(db, loan, body as Schemas['LoanConsentInput']);
    case 'post /consent/ask':
      return askConsent(db, loan);
    case 'post /skipped-months':
      changeMonth(db, loan, 'skip', body as Schemas['SkipLoanMonthInput'], '');
      break;
    case 'post /skipped-months/:skipId/undo':
      changeMonth(db, loan, 'undo', body as Schemas['UndoLoanSkipInput'], requestId);
      break;
    case 'post /change-amount':
      changeMonth(db, loan, 'amount', body as Schemas['ChangeLoanMonthAmountInput'], '');
      break;
    case 'post /additions':
      addWords(db, loan, body as Schemas['LoanAdditionInput']);
      break;
    case 'get /settlements':
      return { items: (db.settlements.get(loan.id) ?? []).map((one) => ({ ...one, ...fileCounts(db.files, 'loan_settlement', one.id) })) };
    case 'get /timeline':
      return { items: db.events.get(loan.id) ?? [] };
  }
  refresh(db, loan);
  return loan;
}
