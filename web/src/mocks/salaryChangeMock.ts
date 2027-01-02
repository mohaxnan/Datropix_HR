import type { Schemas } from '@datropix/api-client';
import { addDays, isCivilDate, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import type { Contract } from '@/modules/people/peopleTypes';
import type { PayComponent, PayLine } from '@/modules/payroll/payrollTypes';
import { printedName } from './entryNames';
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
type Preview = Schemas['EmployeeSalaryChangePreview'];
type Month = Schemas['SalaryDifferenceMonth'];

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
  /** By month: days whose change was settled outside payroll. */
  settledOutside: Map<string, string[]>;
  /** Months paid with other amounts than the pay recorded today. */
  paidDiffers: Set<string>;
  /** Months whose days and hours cannot be worked out again, with the code that says why. */
  cannot: Map<string, string>;
}

const stores = new WeakMap<PeopleDb, Store>();

export function salariesOf(people: PeopleDb): Store {
  let store = stores.get(people);
  if (!store) {
    store = { rows: new Map(), first: new Map(), seq: 0, mayChangeAllowances: true, sent: [], settledOutside: new Map(), paidDiffers: new Set(), cannot: new Map() };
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

const overtimeOf = (wage: number, basic: number, minutes: number) => Math.round(((wage * 2 + basic) * minutes) / (2 * 240 * 60));
const isSent = (status: string) => status === 'REVIEWED' || status === 'APPROVED';
/** The lines of a closed payslip after its corrections. */
export const paidLines = (db: PayrollDb, runId: string, employeeId: string): PayLine[] =>
  db.fixes.findLast((one) => one.run_id === runId && one.employee_id === employeeId && one.cancel_reason !== 'MISTAKE')?.rightLines ??
  (db.payslips.get(runId) ?? []).find((slip) => slip.employee_id === employeeId)?.lines ??
  [];

/**
 * What a change owes for closed months (`salary_preview.rs`). Simplified: the fixed items, overtime and added days; a month is whole at
 * the pay of its last day, and an allowance that a formula gives does not move.
 */
function pastOf(db: PayrollDb, employeeId: string, input: Input, before: Salary): { preview: Preview; corrected: Map<string, PayLine[]> } {
  const store = salariesOf(db.people);
  const from = input.effective_from;
  const runs = runsOf(db, employeeId, monthOf(from));
  const sent = runs.find(({ status }) => isSent(status));
  if (sent) refuse('effective_from', 'MONTH_CLOSED', 409, [{ field: `closed_month:${sent.month}`, code: sent.status }]);
  const person = db.people.employees.find((one) => one.id === employeeId) as { end_date?: string | null };
  const last = lastClosed(runs);
  if (last && person.end_date && person.end_date < `${shiftMonth(last.month, 1)}-01`) refuse('effective_from', 'LAST_MONTH_CLOSED');
  const contract = payingContract(db, employeeId, from);
  const later = laterRows(db.people, contract, from);
  const mine = db.components.filter((one) => one.employee_id === employeeId);
  const months: Month[] = [];
  const not_calculated: Preview['not_calculated'] = [];
  const corrected = new Map<string, PayLine[]>();
  for (let month = monthOf(from); last && month <= last.month; month = shiftMonth(month, 1)) {
    const run = runs.find((one) => one.month === month);
    const slip = run && (db.payslips.get(run.id) ?? []).find((one) => one.employee_id === employeeId);
    if (!run || run.status !== 'LOCKED' || !slip) {
      not_calculated.push({ month, reason: !run ? 'NO_RUN' : run.status === 'SKIPPED' ? 'SKIPPED' : 'NOT_PAID' });
      continue;
    }
    if (store.cannot.has(month)) refuse('effective_from', store.cannot.get(month)!, 409, [{ field: `closed_month:${month}`, code: 'LOCKED' }]);
    if (months.length === 12) refuse('effective_from', 'TOO_MANY_CLOSED_MONTHS');
    const was = payOn(db.people, contract, run.period_end);
    const now = later.filter((row) => row.from <= run.period_end).reduce<Pay>((pay, row) => ({ ...pay, ...row.entered }), amountsOf(input));
    const moves = new Map<string, number>([['BASIC', now.basic_salary - was.basic_salary], ['HOUSING', now.housing_allowance - was.housing_allowance], ['OTHER', now.other_allowances - was.other_allowances]]);
    for (const one of before.allowances) {
      const amount = input.allowances.find(({ id }) => id === one.id)?.amount ?? one.amount;
      if (mine.some(({ id, effective_to }) => id === one.id && (!effective_to || effective_to >= run.period_end))) moves.set(one.code, amount - one.amount);
    }
    const wageBefore = PARTS.reduce((sum, part) => sum + was[part], 0) + mine.filter((one) => validOn(one, run.period_end)).reduce((sum, one) => sum + one.amount, 0);
    const wageNow = wageBefore + [...moves.values()].reduce((sum, one) => sum + one, 0);
    const paid = paidLines(db, run.id, employeeId);
    const next = [...moves].filter(([code, moved]) => moved > 0 && !paid.some((line) => line.code === code)).map(([code]): PayLine => ({ code, kind: 'EARNING', amount: 0, quantity: null, unit: null, rate_bp: null }));
    const lines = [...paid, ...next].map((line): PayLine => {
      if (line.formula) return line;
      if (moves.has(line.code)) return { ...line, amount: line.amount + moves.get(line.code)! };
      const minutes = line.unit === 'MINUTES' ? (line.quantity ?? 0) : 0;
      if (line.code === 'OVERTIME') return { ...line, amount: line.amount + overtimeOf(wageNow, now.basic_salary, minutes) - overtimeOf(wageBefore, was.basic_salary, minutes) };
      const days = ['ABSENCE', 'WORK_DAYS_ADDED', 'WORK_DAYS_DEDUCTED'].includes(line.code) ? (line.quantity ?? 0) : 0;
      return { ...line, amount: line.amount + Math.round((wageNow * days) / 30) - Math.round((wageBefore * days) / 30) };
    });
    const items = lines.flatMap((line, at): Month['items'] => {
      const old = paid[at]?.amount ?? 0;
      if (old === line.amount) return [];
      const named = printedName(line.code);
      return [{ code: line.code, kind: line.kind, name_ar: line.name_ar ?? named.name_ar, name_en: line.name_en ?? named.name_en ?? named.name_ar, before: old, now: line.amount, difference: line.kind === 'DEDUCTION' ? old - line.amount : line.amount - old }];
    });
    const hand = slip.facts.outside_run?.find(({ code }) => code === 'OVERTIME');
    const handNow = hand ? hand.amount + overtimeOf(wageNow, now.basic_salary, hand.minutes ?? 0) - overtimeOf(wageBefore, was.basic_salary, hand.minutes ?? 0) : 0;
    const insured = slip.social_insurance?.insurable_wage ?? null;
    months.push({
      run_id: run.id,
      month,
      items,
      difference: items.reduce((sum, { difference }) => sum + difference, 0),
      ...(hand && handNow !== hand.amount ? { outside_run: { minutes: hand.minutes ?? 0, before: hand.amount, now: handNow, difference: handNow - hand.amount } } : {}),
      paid_differs: store.paidDiffers.has(month),
      days_settled_outside: store.settledOutside.get(month) ?? [],
      insurable_wage_before: insured,
      insurable_wage_now: insured === null ? null : insured + moves.get('BASIC')! + moves.get('HOUSING')!,
    });
    corrected.set(run.id, lines);
  }
  const lowered = months.filter(({ difference }) => difference < 0);
  if (lowered.length > 0) refuse('salary', 'LOWERED_IN_CLOSED_MONTH', 409, lowered.map(({ month }) => ({ field: `closed_month:${month}`, code: 'LOCKED' })));
  const { basic_salary, housing_allowance, other_allowances, allowances } = input;
  const text = JSON.stringify([from, basic_salary, housing_allowance, other_allowances, allowances, months, not_calculated]);
  let hash = 0x811c9dc5;
  for (const char of text) hash = Math.imul(hash ^ char.codePointAt(0)!, 0x01000193) >>> 0;
  return { preview: { check: hash.toString(16), effective_from: from, months, not_calculated, total: months.reduce((sum, { difference }) => sum + difference, 0) }, corrected };
}

/** What `salary_kinds::check` refuses of a correction and of a raise whose closed months are not paid. */
function checkKind(db: PayrollDb, employeeId: string, { kind, past_not_paid: past, effective_from: from, check }: Input) {
  if (kind === 'CORRECTION') {
    const closed = lastClosed(runsOf(db, employeeId, monthOf(from)));
    if (closed) refuse('effective_from', 'MONTH_CLOSED', 409, [{ field: `closed_month:${closed.month}`, code: closed.status }]);
    const now = monthOf(todayCivilDate());
    if (monthOf(from) > (lastClosed(runsOf(db, employeeId, now)) ? shiftMonth(now, 1) : now)) refuse('effective_from', 'CORRECTION_SCHEDULED');
  }
  if (!past) return;
  if (kind !== 'RAISE') refuse('past_not_paid', 'NOT_ALLOWED', 400);
  if (check != null) refuse('check', 'NOT_ALLOWED', 400);
  const length = [...past.reason.trim()].length;
  if (length < 10 || length > 300) refuse('past_not_paid.reason', 'LENGTH', 400);
  if (past.agreed_from >= from) refuse('past_not_paid.agreed_from', 'NOT_BEFORE', 400);
  const last = lastClosed(runsOf(db, employeeId, monthOf(past.agreed_from)));
  if (!last) refuse('past_not_paid', 'NO_CLOSED_MONTH');
  if (from !== `${shiftMonth(last!.month, 1)}-01`) refuse('effective_from', 'NOT_FIRST_OPEN_DAY');
}

/** The raises that `run` pays first and whose closed months are not paid (`salary_kinds::list`), from the history. Simplified: paid in the month they start in. */
function unpaidRaisesOf(db: PayrollDb, run: PayrollDb['runs'][number]): Schemas['RaiseWithoutPastPay'][] {
  if (run.status === 'SKIPPED') return [];
  return db.people.employees.flatMap((person) =>
    person.legal_entity_id !== run.legal_entity_id ? [] : (db.people.events.get(person.id) ?? []).flatMap((event) => {
      const past = event.past_not_paid;
      if (!past || monthOf(event.effective_date) !== run.month) return [];
      const runs = runsOf(db, person.id, monthOf(past.agreed_from)).filter(({ month }) => month < run.month);
      return [{
        employee: { id: person.id, employee_code: person.employee_code, full_name_ar: person.full_name_ar, full_name_en: person.full_name_en },
        agreed_from: past.agreed_from,
        effective_from: event.effective_date,
        months: db.unpaidMonths ?? runs.map(({ month, status }) => ({ month, state: status === 'SKIPPED' ? 'SKIPPED' as const : isOpen(status) ? 'OPEN' as const : 'NOT_PAID' as const, agreed_amount: null, paid_amount: null })).sort((a, b) => a.month.localeCompare(b.month)),
        not_paid_reason: past.reason,
        reason: event.reason ?? null,
        changes: event.changes,
        allowance_names: [],
        recorded_by: null,
        recorded_at: event.created_at,
        history_event_id: event.id,
      }];
    }),
  );
}

/** Records a change as the server does; a refusal is thrown. Tests use it for what somebody else saves meanwhile. */
export function changeSalary(db: PayrollDb, employeeId: string, input: Input): Change;
/** `onlyShown`: what the preview answers, and nothing is recorded. */
export function changeSalary(db: PayrollDb, employeeId: string, input: Input, onlyShown: true): Preview;
export function changeSalary(db: PayrollDb, employeeId: string, input: Input, onlyShown = false): Change | Preview {
  const store = salariesOf(db.people);
  const wrong: Problem[] = PARTS.filter((part) => input[part] < 0).map((field) => ({ field, code: 'NEGATIVE' }));
  const length = [...input.reason.trim()].length;
  if (!onlyShown && (length < 3 || length > 300)) wrong.push({ field: 'reason', code: 'LENGTH' });
  if (wrong.length > 0) throw new Refusal(400, wrong);
  if (db.myEmployeeId === employeeId) refuse('employee_id', 'OWN_RECORD');
  const from = input.effective_from;
  const before = salaryOn(db, employeeId, from);
  checkKind(db, employeeId, input);
  const runs = runsOf(db, employeeId, monthOf(from));
  const closed = lastClosed(runs);
  if (closed && !onlyShown && input.check == null) refuse('effective_from', 'MONTH_CLOSED', 409, [{ field: `closed_month:${closed.month}`, code: closed.status }]);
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

  const past = onlyShown || closed ? pastOf(db, employeeId, input, before) : null;
  if (onlyShown) return past!.preview;
  if (past && past.preview.check !== input.check) refuse('check', 'CHANGED');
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
      ...(input.kind ? { salary_change_kind: input.kind } : {}),
      ...(input.past_not_paid ? { past_not_paid: input.past_not_paid } : {}),
      created_at: new Date().toISOString(),
    },
    ...(db.people.events.get(employeeId) ?? []),
  ]);
  const differences = (past?.preview.months ?? []).flatMap((month): NonNullable<Change['differences']> => {
    if (month.items.length === 0 && !month.outside_run) return [];
    const correction_id = `96000000-0000-4000-8000-${String(++db.seq).padStart(12, '0')}`;
    db.fixes.push({
      id: correction_id,
      run_id: month.run_id,
      employee_id: employeeId,
      seq: db.fixes.filter((one) => one.run_id === month.run_id && one.employee_id === employeeId).length + 1,
      wrongLines: paidLines(db, month.run_id, employeeId),
      rightLines: past!.corrected.get(month.run_id)!,
      byHand: [],
      reason: input.reason.trim(),
      consent_on: null,
      created_at: new Date().toISOString(),
      cancelled_at: null,
      cancel_reason: null,
      salary_change: { id, insurable_wage_before: month.insurable_wage_before, insurable_wage_now: month.insurable_wage_now, ...(month.outside_run ? { outside_run: month.outside_run } : {}) },
    });
    return [{ correction_id, run_id: month.run_id, month: month.month, difference: month.difference, ...(month.outside_run ? { outside_run: month.outside_run } : {}), days_settled_outside: month.days_settled_outside ?? [] }];
  });
  return {
    id,
    differences,
    history_event_id: line,
    moved_later: moved,
    runs: runs.filter(({ status }) => isOpen(status)).map((run) => ({ run_id: run.id, month: run.month, status: run.status, needs_recalculation: run.status === 'CALCULATED' })),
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
    http.get('*/v1/payroll/runs/:run/raises-without-past-pay', ({ params }) => {
      const run = db.runs.find(({ id }) => id === params.run);
      return answer(() => (run ? { items: unpaidRaisesOf(db, run) } : refuse('run_id', 'NOT_FOUND', 404)));
    }),
    http.get('*/v1/payroll/employees/:employeeId/salary', ({ params, request }) => {
      const on = new URL(request.url).searchParams.get('on');
      return answer(() => salaryOn(db, String(params.employeeId), on && isCivilDate(on) ? on : todayCivilDate()));
    }),
    http.post('*/v1/payroll/employees/:employeeId/salary-changes/preview', async ({ params, request }) => {
      const input = (await request.json()) as Input;
      return answer(() => changeSalary(db, String(params.employeeId), input, true));
    }),
    http.post('*/v1/payroll/employees/:employeeId/salary-changes', async ({ params, request }) => {
      const input = (await request.json()) as Input;
      salariesOf(db.people).sent.push(input);
      return answer(() => changeSalary(db, String(params.employeeId), input), 201);
    }),
  ];
}
