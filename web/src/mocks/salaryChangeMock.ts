import type { Schemas } from '@datropix/api-client';
import { addDays, isCivilDate, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import type { Contract } from '@/modules/people/peopleTypes';
import type { PayComponent } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';
import type { PeopleDb } from './peopleData';

/**
 * The salary of a person from a date on (T-0278 S0), with the rules of `backend/crates/payroll/src/salary.rs` and
 * `people/src/pay_changes.rs`: the same checks in the same order, the same error codes. Simplified: a new allowance by name
 * is not taken (the web sends none). Synthetic only.
 */

type Salary = Schemas['EmployeeSalary'];
type Input = Schemas['EmployeeSalaryChangeInput'];
type Change = Schemas['EmployeeSalaryChange'];
type Later = Schemas['LaterSalary'];

const PARTS = ['basic_salary', 'housing_allowance', 'other_allowances'] as const;
const PART_CODES = { basic_salary: 'BASIC_SALARY', housing_allowance: 'HOUSING_ALLOWANCE', other_allowances: 'OTHER_ALLOWANCES' } as const;
type Pay = Record<(typeof PARTS)[number], number>;

/** One row of `contract_pay_changes`; `entered` = what HR typed for this date, the rest follows the date before. */
interface Row {
  no: number;
  from: string;
  pay: Pay;
  entered: Partial<Pay>;
}

interface Store {
  rows: Map<string, Row[]>;
  /** The pay of the first day of a contract whose pay is dated now. */
  first: Map<string, Pay>;
  seq: number;
  /** The caller holds payroll.component.manage. */
  mayChangeAllowances: boolean;
  /** Every body that was sent, for tests. */
  sent: Input[];
}

const stores = new WeakMap<PeopleDb, Store>();

export function salariesOf(people: PeopleDb): Store {
  let store = stores.get(people);
  if (!store) {
    store = { rows: new Map(), first: new Map(), seq: 0, mayChangeAllowances: true, sent: [] };
    stores.set(people, store);
  }
  return store;
}

const amountsOf = ({ basic_salary, housing_allowance, other_allowances }: Pay): Pay => ({ basic_salary, housing_allowance, other_allowances });
const samePay = (a: Pay, b: Pay) => PARTS.every((part) => a[part] === b[part]);

/** `join_pay_on`: the change with the latest date on or before the day, of one date the last one written. */
export function payOn(people: PeopleDb, contract: Contract, day: string): Pay {
  const store = salariesOf(people);
  const row = (store.rows.get(contract.id) ?? []).filter(({ from }) => from <= day).sort((a, b) => b.from.localeCompare(a.from) || b.no - a.no)[0];
  return row?.pay ?? store.first.get(contract.id) ?? amountsOf(contract);
}

/** The pay a renewal goes on with: the one of the contract's last day. */
export const lastDayPay = (people: PeopleDb, contract: Contract) => payOn(people, contract, contract.end_date ?? '9999-12-31');

const validOn = (component: PayComponent, day: string) => component.effective_from <= day && (!component.effective_to || component.effective_to >= day);
const isOpen = (status: string) => status === 'DRAFT' || status === 'CALCULATED';

type Problem = { field: string; code: string };
class Refusal extends Error {
  readonly status: number;
  readonly details: Problem[];
  constructor(status: number, details: Problem[]) {
    super('refused');
    this.status = status;
    this.details = details;
  }
}
const refuse = (field: string, code: string, status = 409, more: Problem[] = []): never => {
  throw new Refusal(status, [{ field, code }, ...more]);
};

/** The runs that pay him, trial runs left out. */
function runsOf(db: PayrollDb, employeeId: string, fromMonth: string) {
  const entity = db.people.employees.find((one) => one.id === employeeId)?.legal_entity_id;
  return db.runs
    .filter((run) => !run.is_trial && run.month >= fromMonth && run.legal_entity_id === entity)
    .filter((run) => isOpen(run.status) || run.status === 'SKIPPED' || (db.payslips.get(run.id) ?? []).some((slip) => slip.employee_id === employeeId))
    .sort((a, b) => a.month.localeCompare(b.month));
}
const lastClosed = (runs: ReturnType<typeof runsOf>) => runs.filter((run) => !isOpen(run.status)).at(-1);

function payingContract(db: PayrollDb, employeeId: string, day: string): Contract {
  const person = db.people.employees.find((one) => one.id === employeeId);
  if (!person) throw new Refusal(404, []);
  const end = (person as { end_date?: string | null }).end_date;
  if (end && end < day) refuse('effective_from', 'AFTER_LAST_WORKING_DAY');
  const all = [...(db.people.contracts.get(employeeId) ?? [])].sort((a, b) => b.start_date.localeCompare(a.start_date));
  const paying = all.find((one) => one.start_date <= day && (!one.end_date || one.end_date >= day));
  if (paying) return paying;
  const first = all.at(-1);
  return refuse('effective_from', !first ? 'NO_CONTRACT' : day < first.start_date ? 'BEFORE_CONTRACT_START' : 'CONTRACT_ENDED');
}

/** The later changes of a contract, one for each date: its last pay, and the last entry of each amount. */
function laterRows(people: PeopleDb, contract: Contract, day: string): Row[] {
  const byDate = new Map<string, Row>();
  const rows = (salariesOf(people).rows.get(contract.id) ?? []).filter(({ from }) => from > day);
  for (const row of [...rows].sort((a, b) => a.from.localeCompare(b.from) || a.no - b.no)) {
    byDate.set(row.from, { ...row, entered: { ...byDate.get(row.from)?.entered, ...row.entered } });
  }
  return [...byDate.values()];
}

function laterOf(db: PayrollDb, employeeId: string, contract: Contract, on: string): Later[] {
  const mine = db.components.filter((one) => one.employee_id === employeeId);
  const none = { code: null, name_ar: null, name_en: null };
  const contractAmounts = (pay: Partial<Pay>) => PARTS.flatMap((part) => (pay[part] === undefined ? [] : [{ part: PART_CODES[part], ...none, amount: pay[part] }]));
  const allowance = (one: PayComponent, amount: number) => ({ part: 'ALLOWANCE' as const, code: one.code, name_ar: one.name_ar, name_en: one.name_en, amount });
  const changes = laterRows(db.people, contract, on)
    .filter(({ from }) => !contract.end_date || from <= contract.end_date)
    .map(({ from, entered }): Later => {
      const ended = mine.filter((one) => one.effective_to && addDays(one.effective_to, 1) === from && !mine.some((next) => next.code === one.code && validOn(next, from)));
      return { effective_from: from, kind: 'SALARY_CHANGE', amounts: [...contractAmounts(entered), ...ended.map((one) => allowance(one, 0))] };
    });
  const contracts = (db.people.contracts.get(employeeId) ?? [])
    .filter((one) => one.id !== contract.id && one.start_date > on)
    .map((one): Later => ({ effective_from: one.start_date, kind: 'CONTRACT', amounts: contractAmounts(payOn(db.people, one, one.start_date)) }));
  const starting = new Map<string, Later>();
  for (const one of mine.filter(({ effective_from }) => effective_from > on)) {
    const item = starting.get(one.effective_from) ?? { effective_from: one.effective_from, kind: 'ALLOWANCE' as const, amounts: [] };
    item.amounts.push(allowance(one, one.amount));
    starting.set(one.effective_from, item);
  }
  return [...changes, ...contracts, ...starting.values()].sort((a, b) => a.effective_from.localeCompare(b.effective_from));
}

/** Opaque: another text for another day, and after anything recorded about his pay. */
function versionOf(db: PayrollDb, employeeId: string, on: string): string {
  const contracts = db.people.contracts.get(employeeId) ?? [];
  const store = salariesOf(db.people);
  const text = JSON.stringify([
    employeeId,
    on,
    contracts.map((one) => [one.id, one.start_date, one.end_date, store.first.get(one.id) ?? amountsOf(one), store.rows.get(one.id)?.length ?? 0]),
    db.components.filter((one) => one.employee_id === employeeId).map((one) => [one.id, one.amount, one.effective_from, one.effective_to]),
  ]);
  let hash = 0x811c9dc5;
  for (const char of text) hash = Math.imul(hash ^ char.codePointAt(0)!, 0x01000193) >>> 0;
  return hash.toString(16).padStart(8, '0');
}

export function salaryOn(db: PayrollDb, employeeId: string, on: string): Salary {
  const contract = payingContract(db, employeeId, on);
  const pay = payOn(db.people, contract, on);
  const paid = db.components.filter((one) => one.employee_id === employeeId && validOn(one, on)).sort((a, b) => a.code.localeCompare(b.code));
  const closed = lastClosed(runsOf(db, employeeId, monthOf(contract.start_date)));
  const open = closed ? `${shiftMonth(closed.month, 1)}-01` : contract.start_date;
  return {
    employee_id: employeeId,
    on,
    contract_id: contract.id,
    ...pay,
    allowances: paid.map(({ id, code, name_ar, name_en, amount, effective_from, effective_to }) => ({ id, code, name_ar, name_en, amount, effective_from, effective_to: effective_to ?? null })),
    monthly_total: PARTS.reduce((sum, part) => sum + pay[part], 0) + paid.reduce((sum, one) => sum + one.amount, 0),
    later: laterOf(db, employeeId, contract, on),
    earliest_change: open > contract.start_date ? open : contract.start_date,
    can_change_allowances: salariesOf(db.people).mayChangeAllowances,
    version: versionOf(db, employeeId, on),
  };
}

/** Records a change as the server does; a refusal is thrown. Tests use it for what somebody else saves meanwhile. */
export function changeSalary(db: PayrollDb, employeeId: string, input: Input): Change {
  const store = salariesOf(db.people);
  const wrong: Problem[] = PARTS.filter((part) => input[part] < 0).map((field) => ({ field, code: 'NEGATIVE' }));
  const length = [...input.reason.trim()].length;
  if (length < 3 || length > 300) wrong.push({ field: 'reason', code: 'LENGTH' });
  if (wrong.length > 0) throw new Refusal(400, wrong);
  if (db.myEmployeeId === employeeId) refuse('employee_id', 'OWN_RECORD');
  const from = input.effective_from;
  const before = salaryOn(db, employeeId, from);
  const runs = runsOf(db, employeeId, monthOf(from));
  const closed = lastClosed(runs);
  if (closed) refuse('effective_from', 'MONTH_CLOSED', 409, [{ field: `closed_month:${closed.month}`, code: closed.status }]);
  if (before.version !== input.expected_version) refuse('expected_version', 'STALE_VERSION');
  const strange = input.allowances.flatMap((one, index) => (before.allowances.some(({ id }) => id === one.id) ? [] : [{ field: `allowances[${index}].id`, code: 'NOT_PAID_THEN' }]));
  const missing = before.allowances.filter(({ id }) => !input.allowances.some((one) => one.id === id));
  if (strange.length > 0) throw new Refusal(400, strange);
  if (missing.length > 0) refuse('allowances', 'MISSING', 400, missing.map(({ id }) => ({ field: `allowance:${id}`, code: 'MISSING' })));
  const moves = before.allowances.flatMap((one) => {
    const amount = input.allowances.find(({ id }) => id === one.id)!.amount;
    return amount === one.amount ? [] : [{ ...one, amount }];
  });
  const old = amountsOf(before);
  const pay = amountsOf(input);
  if (samePay(old, pay) && moves.length === 0) refuse('salary', 'NO_CHANGE', 400);
  if (moves.length > 0 && !store.mayChangeAllowances) throw new Refusal(403, []);
  if (before.later.length > 0 && !input.keep_later_changes) {
    refuse('keep_later_changes', 'LATER_PAY_EXISTS', 409, before.later.flatMap((later) => [
      { field: `later_pay:${later.effective_from}`, code: later.kind },
      ...later.amounts.map((one) => ({ field: `later_pay:${later.effective_from}:${one.part}${one.code ? `:${one.code}` : ''}`, code: String(one.amount) })),
    ]));
  }

  const contract = payingContract(db, employeeId, from);
  const later = laterRows(db.people, contract, from);
  if (!store.first.has(contract.id)) store.first.set(contract.id, amountsOf(contract));
  const rows = store.rows.get(contract.id) ?? [];
  const next = () => rows.length + 1;
  const entered = Object.fromEntries(PARTS.filter((part) => pay[part] !== old[part]).map((part) => [part, pay[part]]));
  rows.push({ no: next(), from, pay, entered });
  const moved: Change['moved_later'] = [];
  let previous = pay;
  for (const row of later) {
    const now = { ...previous, ...row.entered };
    if (!samePay(now, row.pay)) {
      rows.push({ no: next(), from: row.from, pay: now, entered: {} });
      if (!contract.end_date || row.from <= contract.end_date) moved.push({ effective_from: row.from, ...now });
    }
    previous = now;
  }
  store.rows.set(contract.id, rows);
  for (const move of moves) {
    const at = db.components.findIndex(({ id }) => id === move.id);
    const stored = db.components[at]!;
    if (stored.effective_from === from) db.components.splice(at, 1);
    else db.components[at] = { ...stored, effective_to: addDays(from, -1) };
    if (move.amount > 0) db.components.push({ ...stored, id: `91000000-0000-4000-8000-${String(700_000 + ++store.seq).padStart(12, '0')}`, amount: move.amount, effective_from: from });
  }
  // `contracts` shows what is paid today, and that its amounts are not edited there any more.
  const today = todayCivilDate();
  const now = payOn(db.people, contract, today < contract.start_date ? contract.start_date : today);
  const shown = { ...contract, ...now, total_salary: PARTS.reduce((sum, part) => sum + now[part], 0), pay_is_dated: true };
  db.people.contracts.set(employeeId, (db.people.contracts.get(employeeId) ?? []).map((one) => (one.id === contract.id ? shown : one)));
  for (const run of runs) if (run.status === 'CALCULATED') run.needs_recalculation = true;
  const id = `0fa00000-0000-4000-8000-${String(++store.seq).padStart(12, '0')}`;
  const line = `0f500000-0000-4000-8000-${String(store.seq).padStart(12, '0')}`;
  db.people.events.set(employeeId, [
    {
      id: line,
      employee_id: employeeId,
      event_type: 'SALARY_CHANGE',
      effective_date: from,
      changes: Object.entries(entered).map(([field, after]) => ({ field, before: String(old[field as keyof Pay]), after: String(after) })),
      reason: input.reason.trim(),
      created_at: new Date().toISOString(),
    },
    ...(db.people.events.get(employeeId) ?? []),
  ]);
  return {
    id,
    history_event_id: line,
    moved_later: moved,
    runs: runs.map((run) => ({ run_id: run.id, month: run.month, status: run.status, needs_recalculation: run.status === 'CALCULATED' })),
    salary: salaryOn(db, employeeId, from),
  };
}

function answer(run: () => object, status = 200) {
  try {
    return HttpResponse.json(run(), { status });
  } catch (error) {
    if (!(error instanceof Refusal)) throw error;
    const code = { 400: 'VALIDATION_FAILED', 403: 'FORBIDDEN', 404: 'NOT_FOUND' }[error.status] ?? 'CONFLICT';
    return HttpResponse.json({ error: { code, message: code, request_id: 'req-salary', details: error.details } }, { status: error.status });
  }
}

export function createSalaryChangeHandlers(db: PayrollDb): RequestHandler[] {
  return [
    http.get('*/v1/payroll/employees/:employeeId/salary', ({ params, request }) => {
      const on = new URL(request.url).searchParams.get('on');
      return answer(() => salaryOn(db, String(params.employeeId), on && isCivilDate(on) ? on : todayCivilDate()));
    }),
    http.post('*/v1/payroll/employees/:employeeId/salary-changes', async ({ params, request }) => {
      const input = (await request.json()) as Input;
      salariesOf(db.people).sent.push(input);
      return answer(() => changeSalary(db, String(params.employeeId), input), 201);
    }),
  ];
}
