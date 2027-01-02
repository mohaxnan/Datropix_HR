import type { Schemas } from '@datropix/api-client';
import { todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import type { Loan, LoanInput, LoanInstallment } from '@/modules/loans/loanTypes';
import { MAX_INSTALLMENTS, MAX_PRINCIPAL, MIN_PRINCIPAL, NOTE_MAX, requestedPlan } from '@/modules/loans/loansModel';
import { type FilesDb, fileCounts, takeFiles } from './filesHandlers';
import { type LoanEntitiesMock, createLoanEntities, loanEntityHandlers } from './loanEntityHandlers';
import { type LoanTypesMock, chosenType, createLoanTypes, loanTypeHandlers, ofEntity, waysOf } from './loanTypeHandlers';
import type { LoanRuns } from './loanMonths';
import { consentCheck, consentProblem, putAnswer, stops } from './loansConsent';
import { Refusal, actOnLoan, isFree, payoutProblem, previewLoan, record, refresh, sumOf } from './loansRules';
import { type PeopleDb, createPeopleDb } from './peopleData';

/**
 * MSW handlers for `/v1/loans/*` after the rules of the T-0154 B1 backend (`loansRules.ts`).
 * `approveLoan` and `decideChange` stand in for the approvals decision. Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
export const loanUuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

export interface LoansDb {
  people: PeopleDb;
  /** The file store, for the signed papers (T-0208): {@link linkLoanPapers}. */
  files?: FilesDb;
  loans: Loan[];
  /** The company's types (T-0279 S4). A loan holds the names object of its type, so a rename shows on it. */
  types: LoanTypesMock;
  /** What the legal entities have of their own (T-0280 S4c). */
  entities: LoanEntitiesMock;
  /** The policy key `loans.advance_enabled`. */
  advanceEnabled: boolean;
  /** The employees' change requests, newest first. */
  changes: Schemas['LoanChangeRequest'][];
  /** What happened to each loan, oldest first. */
  events: Map<string, Schemas['LoanTimelineEntry'][]>;
  /** The recorded early payments of each loan, oldest first (T-0279 S3). */
  settlements: Map<string, Schemas['LoanSettlement'][]>;
  /** What was stored under an `idempotency_key`. */
  sent: Map<string, { content: string; loan: string; payment?: { payment_id: string; settled_amount: number }; forgiven?: number }>;
  /** Months whose payroll is approved or locked: nothing can be planned in them. */
  lockedMonths: Set<string>;
  /** The largest installment the employee agreed to with his own request, by loan (T-0228). */
  consents: Map<string, number>;
  /** What he answered to the question about a loan, the last answer first. */
  answers: Map<string, Schemas['LoanConsentAnswer'][]>;
  /** Employees without a user: nobody can ask them in the app. */
  withoutAccount: Set<string>;
  /** The notices HR sent him: "loan day", one a day. */
  asked: Set<string>;
  /** The employee a request without `employee_id` is for (the signed-in user; `/v1/leave/me`). */
  meEmployeeId: string;
  /** False = the signed-in user may neither pay out nor manage loans: he says nothing about a payout. */
  decidesPayout?: boolean;
  /** The payroll runs, once {@link linkRunLoans} joined the two mocks (T-0279). */
  runs?: LoanRuns;
  /** The skip an installment had been added for before its own month was skipped, by the later skip. */
  skipSources: Map<string, string | null>;
  today: string;
  seq: number;
}

/** `paid` = the payment is recorded (an approved loan without it waits for its payout). */
function build(db: LoansDb, employeeId: string, input: Omit<LoanInput, 'employee_id'>, approved: boolean, paid = approved): Loan {
  const plan = requestedPlan(input);
  const loan: Loan = {
    id: loanUuid('a0000000', ++db.seq),
    employee_id: employeeId,
    kind: input.kind,
    loan_type: chosenType(db, input)?.names ?? null,
    principal: input.principal,
    installment_count: plan.length,
    first_month: input.first_month,
    status: approved ? 'ACTIVE' : 'PENDING',
    stage: 'AWAITING_APPROVAL',
    payout_way: input.payout_way ?? chosenType(db, input)?.default_payout ?? 'OUTSIDE',
    payout_ways: [],
    payout_run_id: null,
    payout_due_on: input.payout_due_on ?? null,
    disbursement: paid
      ? { paid_on: '2026-12-01', method: 'BANK_TRANSFER', reference: `TRX-${1000 + db.seq}`, note: null, recorded_at: T0 }
      : null,
    schedule_version: 1,
    in_payroll: 0,
    next_installment: null,
    ends_after_exit: false,
    consent_at: null,
    completed_via: null,
    approval_request_id: loanUuid('a1000000', db.seq),
    repaid: 0,
    forgiven: 0,
    open_after_forgiving: null,
    outstanding: 0,
    note: input.note ?? null,
    guarantor_names: input.guarantor_names ?? null,
    additions: [],
    installments: plan.map((item): LoanInstallment => ({
      ...item,
      status: 'SCHEDULED',
      state: 'SCHEDULED',
      payroll_run_id: null,
      closed_at: null,
      postponed_from_month: null,
      schedule_version: 1,
    })),
    decided_at: approved ? T0 : null,
    completed_at: null,
    created_at: T0,
  };
  db.loans.push(loan);
  record(db, loan, 'REQUESTED', { at: T0 });
  if (approved) record(db, loan, 'APPROVED', { at: T0 });
  if (paid) record(db, loan, 'DISBURSED', { at: T0, amount: loan.principal });
  refresh(db, loan);
  return loan;
}

/** Installments before the current month were deducted by payroll. */
function deductPast(db: LoansDb, loan: Loan) {
  const current = monthOf(db.today);
  for (const item of loan.installments) {
    if (item.status !== 'SCHEDULED' || item.due_month >= current) continue;
    Object.assign(item, { status: 'DEDUCTED', payroll_run_id: loanUuid('90000000', item.seq), closed_at: T0 });
    record(db, loan, 'INSTALLMENT_DEDUCTED', { at: T0, month: item.due_month, amount: item.amount });
  }
  refresh(db, loan);
}

/**
 * Seeds: an active loan half repaid (employee 1 = "me"), a pending advance, a completed loan, and an
 * approved loan whose payment is not recorded.
 */
export function createLoansDb({
  people = createPeopleDb(),
  today = todayCivilDate(),
  withLoans = true,
}: { people?: PeopleDb; today?: string; withLoans?: boolean } = {}): LoansDb {
  const db: LoansDb = {
    people,
    loans: [],
    types: createLoanTypes(),
    entities: createLoanEntities(),
    advanceEnabled: true,
    changes: [],
    events: new Map(),
    settlements: new Map(),
    sent: new Map(),
    lockedMonths: new Set(),
    consents: new Map(),
    answers: new Map(),
    withoutAccount: new Set(),
    asked: new Set(),
    meEmployeeId: people.employees[0]?.id ?? '',
    skipSources: new Map(),
    today,
    seq: 0,
  };
  const [first, second, third, fourth] = people.employees;
  if (!withLoans || !first || !second || !third) return db;
  const current = monthOf(today);
  deductPast(db, build(db, first.id, { kind: 'LOAN', principal: 1_200_000, installment_count: 6, first_month: shiftMonth(current, -3), note: 'ظرف عائلي' }, true));
  build(db, second.id, { kind: 'ADVANCE', principal: 500_000, installment_count: 1, first_month: shiftMonth(current, 1) }, false);
  deductPast(db, build(db, third.id, { kind: 'LOAN', principal: 300_000, installment_count: 3, first_month: shiftMonth(current, -8) }, true));
  if (fourth) build(db, fourth.id, { kind: 'LOAN', principal: 500_000, installment_count: 5, first_month: shiftMonth(current, 1) }, true, false);
  return db;
}

/** A loan HR requested for an employee: it waits for the approval, or is approved and waits for its payout. */
export function seedLoanFor(db: LoansDb, employeeId: string, input: Omit<LoanInput, 'employee_id'>, approved = false): Loan {
  return build(db, employeeId, input, approved, false);
}

/**
 * For the demo (T-0228): HR requested a loan for the signed-in employee, who has not answered yet; a colleague said no,
 * and another one has no account. The first loan of the seeds runs above the limit and is asked about too.
 */
export function seedConsents(db: LoansDb): { mine: Loan; refused: Loan } {
  const people = db.people.employees;
  const from = shiftMonth(monthOf(db.today), 1);
  const mine = seedLoanFor(db, people[0]!.id, { kind: 'LOAN', principal: 360_000, installment_count: 6, first_month: from, note: null });
  const refused = seedLoanFor(db, people[4]!.id, { kind: 'LOAN', principal: 900_000, installment_count: 6, first_month: from, note: null }, true);
  putAnswer(db, refused, 'REFUSED', T0);
  seedLoanFor(db, people[5]!.id, { kind: 'ADVANCE', principal: 400_000, installment_count: 2, first_month: from, note: null }, true);
  db.withoutAccount.add(people[5]!.id);
  return { mine, refused };
}

/**
 * For the run page (T-0279 S2): one person repays two loans, a long one across the years and an advance; of another one an
 * installment of last month was never deducted, so this run takes it too.
 */
export function seedRunLoans(db: LoansDb): { long: Loan; advance: Loan; carried: Loan | null } {
  const people = db.people.employees;
  const current = monthOf(db.today);
  const long = build(db, people[2]!.id, { kind: 'LOAN', principal: 1_200_000, installment_count: 24, first_month: shiftMonth(current, -6), note: 'تجهيز المنزل' }, true);
  deductPast(db, long);
  const advance = build(db, people[2]!.id, { kind: 'ADVANCE', principal: 80_000, installment_count: 2, first_month: current, note: null }, true);
  if (!people[7]) return { long, advance, carried: null };
  const carried = build(db, people[7].id, { kind: 'LOAN', principal: 180_000, installment_count: 6, first_month: shiftMonth(current, -3), note: null }, true);
  deductPast(db, carried);
  const last = carried.installments.find((item) => item.due_month === shiftMonth(current, -1))!;
  Object.assign(last, { status: 'SCHEDULED', payroll_run_id: null, closed_at: null });
  db.events.set(carried.id, db.events.get(carried.id)!.filter((event) => event.month !== last.due_month));
  refresh(db, carried);
  return { long, advance, carried };
}

/**
 * For the demo (T-0279 S5): two loans that the next run pays out. The first one may also be paid by hand, and its first month is
 * that of the run, as the form of a request fills it. The third is of another company, whose run may still be a trial.
 */
export function seedRunPayouts(db: LoansDb): Loan[] {
  const now = monthOf(db.today);
  const people = db.people.employees;
  const typed = (name: string) => db.types.find(({ names }) => names.name_en === name)!.names;
  return [
    [people[8], 'Car loan', now] as const,
    [people[9], 'Marriage loan', shiftMonth(now, 1)] as const,
    [people.find((person) => person.legal_entity_id !== people[0]?.legal_entity_id && person.status === 'ACTIVE'), 'Car loan', now] as const,
  ].flatMap(([person, name, from]) => {
    if (!person) return [];
    const loan = seedLoanFor(db, person.id, { kind: 'LOAN', principal: 360_000, installment_count: 12, first_month: from, note: null }, true);
    Object.assign(loan, { loan_type: typed(name), payout_way: 'IN_RUN' });
    return [loan];
  });
}

/** The guard of the last approval (`loans::decide_guard`): no loan above the limit without the employee's consent. */
export const loanGuard =
  (db: LoansDb) =>
  ({ request_type_code, entity_ref }: { request_type_code: string; entity_ref: string | null }) => {
    const loan = request_type_code === 'loan' ? db.loans.find((candidate) => candidate.id === entity_ref) : undefined;
    return loan ? consentProblem(db, loan) : null;
  };

/** The counts a loan carries: of its signed papers, and of the files that came with the request. */
export function countsOf(db: LoansDb, loan: Loan): Pick<Loan, 'file_count' | 'unusable_file_count' | 'request_file_count' | 'unusable_request_file_count'> {
  const sent = fileCounts(db.files, 'loan_request_file', loan.id);
  return { ...fileCounts(db.files, 'loan_paper', loan.id), request_file_count: sent.file_count, unusable_request_file_count: sent.unusable_file_count };
}

/** Who adds and removes signed papers and files of the request: nobody removes one of his own loan, a closed loan takes no change. */
export function linkLoanPapers(db: LoansDb, files: FilesDb): void {
  db.files = files;
  files.modules.loan_paper = files.modules.loan_request_file = (id, action) => {
    const loan = db.loans.find((candidate) => candidate.id === id);
    if (!loan) return { status: 404 };
    if (action === 'open' || action === 'check') return null;
    if (action === 'remove' && loan.employee_id === db.meEmployeeId) return { status: 403 };
    return loan.status === 'PENDING' || loan.status === 'ACTIVE' ? null : { status: 409, field: 'loan_id', code: 'LOAN_CLOSED' };
  };
}

/** Who adds and removes the file of an early payment (T-0279 S3): whoever manages loans, also of a closed one, never of his own. */
export function linkSettlementFiles(db: LoansDb, files: FilesDb): void {
  db.files = files;
  files.modules.loan_settlement = (id, action) => {
    const loan = db.loans.find((one) => db.settlements.get(one.id)?.some((settlement) => settlement.id === id));
    if (!loan) return { status: 404 };
    return action !== 'open' && action !== 'check' && loan.employee_id === db.meEmployeeId ? { status: 403 } : null;
  };
}

/** The approvals decision (approved): the loan waits for its payment. */
export function approveLoan(db: LoansDb, loanId: string): void {
  const loan = db.loans.find((candidate) => candidate.id === loanId);
  if (loan?.status !== 'PENDING') return;
  Object.assign(loan, { status: 'ACTIVE', decided_at: T0 });
  record(db, loan, 'APPROVED', { at: T0 });
  refresh(db, loan);
}

/** A calculated payroll run holds the installment. */
export function holdInRun(db: LoansDb, loan: Loan, seq: number): void {
  const item = loan.installments.find((candidate) => candidate.seq === seq);
  if (item) item.payroll_run_id = loanUuid('91000000', seq);
  refresh(db, loan);
}

/** What an end-of-service settlement deducts for one employee (a loan not paid out owes nothing). */
export function outstandingFor(db: LoansDb, employeeId: string): number {
  return sumOf(
    db.loans
      .filter((loan) => loan.employee_id === employeeId && loan.stage === 'REPAYING')
      .flatMap((loan) => loan.installments)
      .filter((item) => item.status === 'SCHEDULED'),
  );
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

const CODES: Readonly<Record<number, string>> = { 400: 'VALIDATION_FAILED', 403: 'FORBIDDEN', 404: 'NOT_FOUND', 409: 'CONFLICT' };

/** The calls on one loan: method, path after the loan id, answer status. */
const ON_ONE_LOAN = [
  ['get', '', 200],
  ['post', '/disburse', 200],
  ['post', '/disbursement/corrections', 200],
  ['post', '/payout-way', 200],
  ['post', '/cancel', 200],
  ['post', '/postpone', 200],
  ['post', '/reschedule', 200],
  ['post', '/reschedule/preview', 200],
  ['post', '/settle', 200],
  ['post', '/forgive', 200],
  ['get', '/change-requests', 200],
  ['post', '/change-requests', 201],
  ['post', '/change-requests/:requestId/close', 200],
  ['post', '/change-requests/:requestId/withdraw', 200],
  ['get', '/consent', 200],
  ['post', '/consent', 200],
  ['post', '/consent/ask', 200],
  ['post', '/skipped-months', 200],
  ['post', '/skipped-months/:skipId/undo', 200],
  ['post', '/change-amount', 200],
  ['post', '/additions', 200],
  ['get', '/settlements', 200],
  ['get', '/timeline', 200],
] as const;

const KEY_REUSED = { field: 'idempotency_key', code: 'KEY_REUSED' };

/** As `types::chosen`, then the line of the policy about advances. */
function typeRefusal(db: LoansDb, input: LoanInput) {
  const type = chosenType(db, input);
  if (!type) return error(400, 'VALIDATION_FAILED', [{ field: 'loan_type_id', code: 'NOT_FOUND' }]);
  if (type.kind !== input.kind) return error(400, 'VALIDATION_FAILED', [{ field: 'kind', code: 'OTHER_KIND' }]);
  const entity = db.people.employees.find(({ id }) => id === (input.employee_id ?? db.meEmployeeId))?.legal_entity_id;
  if ((entity ? ofEntity(db, type, entity) : type).stopped_at) return error(409, 'CONFLICT', [{ field: 'loan_type_id', code: 'TYPE_STOPPED' }]);
  return type.kind === 'ADVANCE' && !db.advanceEnabled ? error(409, 'CONFLICT', [{ field: 'eligibility', code: 'ADVANCE_DISABLED' }]) : null;
}

/** The checks of a request, the same for its preview. */
function problemsOf(db: LoansDb, input: LoanInput): Array<{ field: string; code: string }> {
  const employee = db.people.employees.find((candidate) => candidate.id === (input.employee_id ?? db.meEmployeeId));
  if (!employee) return [{ field: 'employee_id', code: input.employee_id ? 'NOT_FOUND' : 'NOT_LINKED' }];
  if (employee.status !== 'ACTIVE') return [{ field: 'employee_id', code: 'INACTIVE' }];
  const problems: Array<{ field: string; code: string }> = [];
  if (!(input.principal >= MIN_PRINCIPAL && input.principal <= MAX_PRINCIPAL)) problems.push({ field: 'principal', code: 'OUT_OF_RANGE' });
  const count = input.installment_count;
  if ((count == null) === (input.monthly_amount == null)) problems.push({ field: 'installment_count', code: 'ONE_OF' });
  else if (count != null && !(count >= 1 && count <= MAX_INSTALLMENTS)) problems.push({ field: 'installment_count', code: 'OUT_OF_RANGE' });
  else if (count != null && input.principal < count) problems.push({ field: 'installment_count', code: 'TOO_MANY_FOR_PRINCIPAL' });
  else if (input.monthly_amount != null && Math.ceil(input.principal / input.monthly_amount) > MAX_INSTALLMENTS) problems.push({ field: 'monthly_amount', code: 'TOO_SMALL' });
  if (!/^\d{4}-\d{2}$/.test(input.first_month ?? '')) problems.push({ field: 'first_month', code: 'INVALID_FORMAT' });
  else if (input.first_month < monthOf(db.today)) problems.push({ field: 'first_month', code: 'IN_THE_PAST' });
  if ((input.note ?? '').length > NOTE_MAX) problems.push({ field: 'note', code: 'TOO_LONG' });
  if ((input.guarantor_names ?? '').length > NOTE_MAX) problems.push({ field: 'guarantor_names', code: 'TOO_LONG' });
  return problems;
}

export function createLoansHandlers(db: LoansDb): RequestHandler[] {
  const matching = (request: Request) => {
    const query = new URL(request.url).searchParams;
    const is = (name: string, value: string) => !query.get(name) || query.get(name) === value;
    return db.loans.filter(
      (loan) => is('status', loan.status) && is('stage', loan.stage) && is('kind', loan.kind) && is('loan_type_id', loan.loan_type?.id ?? '') && is('employee_id', loan.employee_id),
    );
  };
  const withCheck = (loan: Loan): Loan => {
    const check = consentCheck(db, loan);
    return { ...loan, payout_ways: waysOf(db, loan), ...countsOf(db, loan), ...(check ? { consent_check: check } : {}) };
  };
  return [
    ...loanTypeHandlers(db),
    ...loanEntityHandlers(db),
    http.post('*/v1/loans/preview', async ({ request }) => {
      const input = (await request.json()) as LoanInput;
      const type = typeRefusal(db, input);
      if (type) return type;
      const problems = problemsOf(db, input);
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      const payout = payoutProblem(db, input);
      if (payout) return error(payout.status, CODES[payout.status]!, payout.details);
      return HttpResponse.json(previewLoan(db, input.employee_id ?? db.meEmployeeId, input));
    }),
    http.get('*/v1/loans/missing-consent', () => {
      const items = db.loans.flatMap((loan): Schemas['LoanMissingConsent'][] => {
        const check = loan.status === 'ACTIVE' ? consentCheck(db, loan) : undefined;
        const employee = db.people.employees.find((one) => one.id === loan.employee_id);
        if (!check || !stops(check) || !employee) return [];
        const { id, employee_code, full_name_ar, full_name_en } = employee;
        const open_amount = sumOf(loan.installments.filter((item) => item.status === 'SCHEDULED'));
        return [{ loan_id: loan.id, employee: { id, employee_code, full_name_ar, full_name_en }, kind: loan.kind, loan_type: loan.loan_type, stage: loan.stage, open_amount, check }];
      });
      return HttpResponse.json({ items });
    }),
    http.get('*/v1/loans', ({ request }) => HttpResponse.json({ items: matching(request).reverse().map(withCheck), page: { has_more: false, next_cursor: null } })),
    http.get('*/v1/loans/summary', ({ request }) => {
      const loans = matching(request);
      const unpaid = loans.filter((loan) => loan.stage === 'AWAITING_PAYOUT');
      const open = loans.filter((loan) => loan.stage === 'REPAYING').flatMap((loan) => loan.installments.filter((item) => item.status === 'SCHEDULED'));
      const summary: Schemas['LoanSummary'] = {
        count: loans.length,
        principal_total: loans.reduce((sum, loan) => sum + loan.principal, 0),
        repaid_total: loans.reduce((sum, loan) => sum + loan.repaid, 0),
        forgiven_total: loans.reduce((sum, loan) => sum + (loan.forgiven ?? 0), 0),
        outstanding_total: loans.reduce((sum, loan) => sum + loan.outstanding, 0),
        this_month_total: sumOf(open.filter((item) => item.due_month === monthOf(db.today))),
        awaiting_payout: unpaid.length,
        ...(unpaid.length > 0 ? { awaiting_payout_total: unpaid.reduce((sum, loan) => sum + (loan.awaiting_payout_amount ?? 0), 0) } : {}),
        carried: loans.filter((loan) => loan.installments.some((item) => isFree(item) && item.state === 'CARRIED')).length,
        ends_after_exit: loans.filter((loan) => loan.ends_after_exit).length,
      };
      return HttpResponse.json(summary);
    }),
    http.post('*/v1/loans', async ({ request }) => {
      const { idempotency_key: key, ...input } = (await request.json()) as LoanInput;
      const before = key ? db.sent.get(key) : undefined;
      if (before) {
        const loan = db.loans.find(({ id }) => id === before.loan)!;
        return before.content === JSON.stringify(input) ? HttpResponse.json({ ...withCheck(loan), repeated: true }) : error(409, 'CONFLICT', [KEY_REUSED]);
      }
      const type = typeRefusal(db, input);
      if (type) return type;
      const problems = problemsOf(db, input);
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      const payout = payoutProblem(db, input, true);
      if (payout) return error(payout.status, CODES[payout.status]!, payout.details);
      const ids = input.file_ids ?? [];
      const wrong = db.files && ids.length > 0 ? takeFiles(db.files, 'loan_request_file', loanUuid('a0000000', db.seq + 1), ids) : [];
      if (wrong.length > 0) return error(400, 'VALIDATION_FAILED', wrong.map(({ id, code }) => ({ field: `file_ids[${ids.indexOf(id)}]`, code })));
      const employeeId = input.employee_id ?? db.meEmployeeId;
      const loan = build(db, employeeId, input, false);
      if (key) db.sent.set(key, { content: JSON.stringify(input), loan: loan.id });
      // Nobody agrees for somebody else.
      if (input.consent === true && employeeId === db.meEmployeeId) {
        db.consents.set(loan.id, Math.max(...loan.installments.map((item) => item.amount)));
        loan.consent_at = new Date().toISOString();
      }
      return HttpResponse.json({ ...loan, ...countsOf(db, loan), consent_check: consentCheck(db, loan) }, { status: 201 });
    }),
    ...ON_ONE_LOAN.map(([method, path, status]) =>
      http[method](`*/v1/loans/:loanId${path}`, async ({ params, request }) => {
        const loan = db.loans.find((candidate) => candidate.id === String(params.loanId));
        if (!loan) return error(404, 'NOT_FOUND');
        const text = method === 'post' ? await request.text() : '';
        try {
          const answer = actOnLoan(db, loan, `${method} ${path}`, text ? JSON.parse(text) : null, String((params as Record<string, unknown>).requestId ?? (params as Record<string, unknown>).skipId ?? ''));
          const counts = 'principal' in answer && 'installments' in answer ? countsOf(db, loan) : {};
          const check = 'principal' in answer && 'installments' in answer ? consentCheck(db, loan) : undefined;
          return HttpResponse.json({ ...answer, ...counts, ...(check ? { consent_check: check } : {}) }, { status });
        } catch (refused) {
          if (!(refused instanceof Refusal)) throw refused;
          return error(refused.status, CODES[refused.status]!, refused.details);
        }
      }),
    ),
  ];
}
