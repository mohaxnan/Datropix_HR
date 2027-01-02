import { addDays, daysBetween, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { type ExitCase, type ExitCaseInput, REASONS, lawNotice } from '@/modules/eos/exit/exitModel';
import type { TerminationType } from '@/modules/eos/eosTypes';
import { type EosDb, addMockSettlement, giveMockExit } from './eosHandlers';
import { type ExitPlansDb, runMockExitPlan } from './exitPlansMock';
import type { LoansDb } from './loansHandlers';
import { leaves } from './loansRules';
import type { TaskRulesDb } from './taskRulesMock';
import type { TasksDb } from './tasksHandlers';

/**
 * Exit cases (`eos/src/exit_cases.rs`): create, read, confirm, with the refusals and figures the screens meet. The cases are
 * those of the exit plans mock, so a confirmed one shows its plan. Synthetic data only.
 */
export interface ExitCasesDb {
  plans: ExitPlansDb;
  eos: EosDb;
  rules: TaskRulesDb;
  tasks: TasksDb;
  loans?: LoansDb;
  today: string;
  /** The employee record of the signed-in person. */
  me: string | null;
  /** The only owner of the company: his case cannot be confirmed. */
  onlyOwner: string | null;
}

const SETTLEMENT_TYPE: Record<ExitCase['legal_reason'], TerminationType> = {
  RESIGNATION: 'RESIGNATION',
  RESIGNATION_FULL_AWARD: 'RESIGNATION_ART_87',
  EMPLOYEE_LEAVES_ART_81: 'ART_81_EMPLOYEE_EXIT',
  EMPLOYER_WITH_NOTICE: 'EMPLOYER_TERMINATION',
  EMPLOYER_NO_VALID_REASON: 'ART_77_UNLAWFUL',
  DISMISSAL_ART_80: 'ART_80_DISMISSAL',
  PROBATION: 'PROBATION',
  CLOSURE: 'CLOSURE',
  MUTUAL_AGREEMENT: 'MUTUAL_AGREEMENT',
  FIXED_TERM_END: 'CONTRACT_END',
  RETIREMENT: 'RETIREMENT',
  FORCE_MAJEURE: 'FORCE_MAJEURE',
  DEATH_OR_INCAPACITY: 'DEATH',
};

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}
const isOpen = (one: ExitCase) => one.status === 'DRAFT' || one.status === 'IN_PROGRESS';

/** The case with what the server works out of it. */
function view(db: ExitCasesDb, one: ExitCase): ExitCase {
  const contract = db.plans.people.contracts.get(one.employee_id)?.at(-1);
  const fixed = contract?.contract_type === 'FIXED';
  const side = fixed ? null : REASONS[one.legal_reason].notice;
  const required = side ? Math.max(lawNotice(one.legal_reason) ?? 0, one.notice_days ?? 0) : 0;
  const given = Math.max(0, daysBetween(one.notice_date, one.last_working_day));
  const short = Math.max(0, required - given);
  const owedBy = required > 0 ? side : null;
  const dueBy = addDays(one.last_working_day, one.initiated_by === 'EMPLOYEE' ? 14 : 7);
  const warnings = [
    ...(contract ? [] : ['NO_CONTRACT']),
    ...(owedBy && !fixed ? ['MONTHLY_PAY_ASSUMED'] : []),
    ...(owedBy === 'EMPLOYER' ? ['JOB_SEARCH_DAY'] : []),
    ...(short > 0 && owedBy === 'EMPLOYER' ? ['NOTICE_PAY_OWED'] : []),
    ...(short > 0 && owedBy === 'EMPLOYEE' ? [one.consent_on ? 'RELEASED_BY_CONSENT' : 'NOTICE_OWED_BY_EMPLOYEE'] : []),
    ...(short > 0 && one.legal_reason === 'EMPLOYER_NO_VALID_REASON' ? ['NOTICE_AND_COMPENSATION_BOTH'] : []),
    ...(one.legal_reason === 'DISMISSAL_ART_80' && !one.objection_heard_on ? ['OBJECTION_DATE_MISSING'] : []),
    ...(one.legal_reason === 'MUTUAL_AGREEMENT' && !one.consent_on ? ['CONSENT_DATE_MISSING'] : []),
    ...(one.legal_reason === 'RESIGNATION_FULL_AWARD' && !one.art87_case ? ['ART87_CASE_MISSING'] : []),
    ...(isOpen(one) && db.today > dueBy ? ['PAYMENT_OVERDUE'] : []),
    ...(isOpen(one) && db.onlyOwner === one.employee_id ? ['ONLY_ADMIN'] : []),
  ];
  const submitted = one.resignation_submitted_on;
  return {
    ...one,
    notice_required_days: required,
    notice_given_days: given,
    notice_shortfall_days: short,
    notice_owed_by: owedBy,
    due_by: dueBy,
    deemed_accepted_on: submitted ? (one.deferred_until ?? addDays(submitted, 30)) : null,
    withdrawal_open_until: submitted ? addDays(submitted, 7) : null,
    settlement_status: db.eos.settlements.find(({ id }) => id === one.settlement_id)?.status ?? null,
    warnings,
  };
}

/** What the server refuses on the terms (400), as far as the form lets it through. */
function problems(db: ExitCasesDb, input: ExitCaseInput): Array<{ field: string; code: string }> {
  const found: Array<{ field: string; code: string }> = [];
  const employee = db.plans.people.employees.find(({ id }) => id === input.employee_id);
  if (!employee) return [{ field: 'employee_id', code: 'NOT_FOUND' }];
  const fixed = db.plans.people.contracts.get(employee.id)?.at(-1)?.contract_type === 'FIXED';
  if (!REASONS[input.legal_reason].by.includes(input.initiated_by)) found.push({ field: 'initiated_by', code: 'NOT_FOR_REASON' });
  if (input.last_working_day < input.notice_date) found.push({ field: 'last_working_day', code: 'BEFORE_NOTICE_DATE' });
  if (input.last_working_day < employee.hire_date) found.push({ field: 'last_working_day', code: 'BEFORE_HIRE_DATE' });
  if (typeof input.notice_days === 'number' && (fixed || !REASONS[input.legal_reason].notice)) found.push({ field: 'notice_days', code: 'NOT_FOR_REASON' });
  if (input.legal_reason.startsWith('RESIGNATION') && !input.resignation_submitted_on) found.push({ field: 'resignation_submitted_on', code: 'REQUIRED' });
  if (input.art87_case && input.art87_case !== 'FORCE_MAJEURE' && employee.gender !== 'FEMALE') found.push({ field: 'art87_case', code: 'NOT_FOR_GENDER' });
  return found;
}

/** Demo and tests: a DRAFT case as `POST /v1/eos/exit-cases` saves it. */
export function addMockExitCase(db: ExitCasesDb, input: ExitCaseInput): ExitCase {
  db.plans.seq += 1;
  const at = new Date().toISOString();
  const one = {
    internal_reason: null,
    rehire_eligible: null,
    notice_days: null,
    resignation_submitted_on: null,
    deferred_until: null,
    deferral_reason: null,
    objection_heard_on: null,
    consent_on: null,
    art87_case: null,
    art87_date: null,
    takeover_employee_id: null,
    ...input,
    access_ends: input.access_ends ?? 'END_OF_LAST_DAY',
    id: `7e300000-0000-4000-8000-${String(db.plans.seq).padStart(12, '0')}`,
    articles: '',
    settlement_type: SETTLEMENT_TYPE[input.legal_reason],
    status: 'DRAFT',
    version: 1,
    settlement_id: null,
    settlement_status: null,
    cancel_reason: null,
    cancel_note: null,
    confirmed_at: null,
    cancelled_at: null,
    created_at: at,
    events: [{ id: `7e310000-0000-4000-8000-${String(db.plans.seq).padStart(12, '0')}`, kind: 'CREATED', changes: {}, actor_membership_id: null, created_at: at }],
  } as unknown as ExitCase;
  db.plans.cases.unshift(one);
  return one;
}

export function createExitCasesDb(parts: Pick<ExitCasesDb, 'plans' | 'eos' | 'rules' | 'tasks' | 'loans'>): ExitCasesDb {
  return { ...parts, today: todayCivilDate(), me: null, onlyOwner: null };
}

/** DRAFT → IN_PROGRESS: the settlement draft is made and the plan that fits runs. */
export function confirmMockExitCase(db: ExitCasesDb, one: ExitCase): void {
  const shown = view(db, one);
  const settlement = addMockSettlement(db.eos, { employee_id: one.employee_id, termination_type: one.settlement_type, last_working_day: one.last_working_day });
  giveMockExit(db.eos, settlement, { initiated_by: one.initiated_by, notice_owed_by: shown.notice_owed_by, required: shown.notice_required_days, given: shown.notice_given_days });
  if (db.loans) leaves(db.loans, one.employee_id);
  Object.assign(one, { status: 'IN_PROGRESS', settlement_id: settlement.id, confirmed_at: new Date().toISOString(), version: one.version + 1 });
  runMockExitPlan(db.plans, db.rules, db.tasks, one.id, one.employee_id, settlement.id);
}

export function createExitCasesHandlers(db: ExitCasesDb): RequestHandler[] {
  const { plans } = db;
  const find = (id: unknown) => plans.cases.find((one) => one.id === id);
  const own = (employeeId: string) => (db.me === employeeId ? error(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'SELF_EXIT_CASE' }]) : null);
  return [
    http.get('*/v1/people/employees/:id/exit-case', ({ params }) => {
      if (!plans.mayReadExit) return error(403, 'FORBIDDEN');
      const one = plans.cases.find((item) => item.employee_id === params.id && isOpen(item));
      return one ? HttpResponse.json(view(db, one)) : error(404, 'NOT_FOUND');
    }),
    http.get('*/v1/eos/exit-cases/:id', ({ params }) => {
      if (!plans.mayReadExit) return error(403, 'FORBIDDEN');
      const one = find(params.id);
      return one ? HttpResponse.json(view(db, one)) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/eos/exit-cases', async ({ request }) => {
      const input = (await request.json()) as ExitCaseInput;
      const mine = own(input.employee_id);
      if (mine) return mine;
      const wrong = problems(db, input);
      if (wrong.length > 0) return error(400, 'VALIDATION_FAILED', wrong);
      if (plans.cases.some((one) => one.employee_id === input.employee_id && isOpen(one))) return error(409, 'CONFLICT', [{ field: 'employee_id', code: 'OPEN_CASE' }]);
      return HttpResponse.json(view(db, addMockExitCase(db, input)), { status: 201 });
    }),
    http.post('*/v1/eos/exit-cases/:id/confirm', async ({ params, request }) => {
      const one = find(params.id);
      const { version } = (await request.json()) as { version: number };
      if (!one) return error(404, 'NOT_FOUND');
      if (one.version !== version) return error(409, 'CONFLICT', [{ field: 'version', code: 'STALE_VERSION' }]);
      if (one.status !== 'DRAFT') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_DRAFT' }]);
      const mine = own(one.employee_id);
      if (mine) return mine;
      if (view(db, one).warnings.some((code) => code.endsWith('_MISSING'))) return error(400, 'VALIDATION_FAILED', [{ field: 'objection_heard_on', code: 'REQUIRED' }]);
      if (db.onlyOwner === one.employee_id) return error(409, 'CONFLICT', [{ field: 'employee_id', code: 'LAST_ADMIN' }]);
      const sent = db.eos.settlements.find((item) => item.employee_id === one.employee_id && (item.status === 'PENDING_APPROVAL' || item.status === 'CONFIRMED'));
      if (sent) return error(409, 'CONFLICT', [{ field: 'settlement', code: sent.status === 'CONFIRMED' ? 'SETTLEMENT_CONFIRMED' : 'SETTLEMENT_PENDING' }]);
      confirmMockExitCase(db, one);
      return HttpResponse.json(view(db, one));
    }),
  ];
}
