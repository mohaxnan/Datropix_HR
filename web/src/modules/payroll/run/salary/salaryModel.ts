import { addDays } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import { readUnits } from '@/lib/numbers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import type { PayrollRun } from '../../payrollTypes';
import { closedMonths } from './pastModel';
import type { LaterSalary, Salary, SalaryChangeInput } from './salaryApi';

// What HR types about a salary and what the server will do with it (T-0278 S6). Whole halalas only; the rule of a month,
// of closed months and of later dates is the server's (`payroll::salary`), said here in advance and never decided here.

/** The three amounts of the contract, and `allowance:<code>` for each recurring allowance: its code is the same on every date, its id is not. */
export type PartKey = 'basic_salary' | 'housing_allowance' | 'other_allowances' | `allowance:${string}`;

export interface Part {
  key: PartKey;
  amount: number;
  /** Null for the amounts of the contract. */
  allowance: Salary['allowances'][number] | null;
}

/** What is typed, only where something is: a part that nobody touched follows the pay of the chosen date. */
export type Typed = Readonly<Partial<Record<PartKey, string>>>;

/** `MAX_AMOUNT` of the server. */
const MAX_AMOUNT = 100_000_000_000;

/** The parts in the order of the form: the contract's basic and housing, his allowances, the rest. */
export function partsOf(salary: Salary): Part[] {
  const own = (key: 'basic_salary' | 'housing_allowance' | 'other_allowances'): Part => ({ key, amount: salary[key], allowance: null });
  const allowances = salary.allowances.map((allowance): Part => ({ key: `allowance:${allowance.code}`, amount: allowance.amount, allowance }));
  return [own('basic_salary'), own('housing_allowance'), ...allowances, own('other_allowances')];
}

/** A typed amount in halalas, 0 included; null when it is not one. */
export function readAmount(text: string): number | null {
  const halalas = readUnits(text, { decimals: 2, digits: 10, money: true });
  return halalas !== null && halalas <= MAX_AMOUNT ? halalas : null;
}

export interface NewPart extends Part {
  /** From the date on; null = what is typed is no amount. */
  next: number | null;
}

export const newParts = (salary: Salary, typed: Typed): NewPart[] =>
  partsOf(salary).map((part) => {
    const text = typed[part.key];
    return { ...part, next: text === undefined ? part.amount : readAmount(text) };
  });

export const isChanged = (parts: readonly NewPart[]) => changedParts(parts).length > 0;

/** Null while one of them is no amount. */
export function newTotal(parts: readonly NewPart[]): number | null {
  let total = 0;
  for (const { next } of parts) {
    if (next === null) return null;
    total += next;
  }
  return total;
}

/** The body, once every part is an amount: also what did not change, as the server asks. */
export function toInput(salary: Salary, parts: readonly NewPart[], reason: string, keepLater: boolean): SalaryChangeInput {
  const next = (key: PartKey) => parts.find((part) => part.key === key)?.next ?? 0;
  return {
    effective_from: salary.on,
    basic_salary: next('basic_salary'),
    housing_allowance: next('housing_allowance'),
    other_allowances: next('other_allowances'),
    allowances: parts.flatMap(({ allowance, amount, next: now }) => (allowance ? [{ id: allowance.id, amount: now ?? amount }] : [])),
    reason: reason.trim(),
    expected_version: salary.version,
    keep_later_changes: keepLater,
  };
}

/** The pay of the date is what was sent: an allowance that was changed has another id by then, never another code. */
export function paysWhatWasSent(before: Salary, sent: SalaryChangeInput, now: Salary): boolean {
  if (now.on !== sent.effective_from) return false;
  if (now.basic_salary !== sent.basic_salary || now.housing_allowance !== sent.housing_allowance || now.other_allowances !== sent.other_allowances) return false;
  const expected = new Map<string, number>();
  for (const { id, amount } of sent.allowances) {
    const code = before.allowances.find((allowance) => allowance.id === id)?.code;
    if (code && amount > 0) expected.set(code, amount);
  }
  return now.allowances.length === expected.size && now.allowances.every(({ code, amount }) => expected.get(code) === amount);
}

export interface Moved {
  part: Part;
  /** Null = he was not, or is no longer, paid it on that day. */
  was: number | null;
  now: number | null;
}

/** What became another amount between two readings of the same day. */
export function movedParts(before: Salary, now: Salary): Moved[] {
  const old = new Map(partsOf(before).map((part) => [part.key, part]));
  const fresh = new Map(partsOf(now).map((part) => [part.key, part]));
  return [...new Set([...old.keys(), ...fresh.keys()])].flatMap((key) => {
    const was = old.get(key);
    const is = fresh.get(key);
    return was?.amount === is?.amount ? [] : [{ part: (is ?? was)!, was: was?.amount ?? null, now: is?.amount ?? null }];
  });
}

/** The day on which an allowance goes on with another amount, straight after its last day; null = it ends then, or has no last day. */
export function goesOn({ later }: Pick<Salary, 'later'>, { code, effective_to }: Salary['allowances'][number]): string | null {
  const next = effective_to ? addDays(effective_to, 1) : null;
  return next && later.some(({ effective_from, amounts }) => effective_from === next && amounts.some((one) => one.code === code && one.amount > 0)) ? next : null;
}

/** Allowances that are still paid, but until another day: one that was taken away and given back has no end (q970-14). */
export const movedEnds = (before: Salary, now: Salary): Part[] =>
  partsOf(now).filter(({ key, allowance }) => {
    const was = partsOf(before).find((part) => part.key === key)?.allowance;
    // Going on with another amount is said with the later dates.
    return !!was && !!allowance && !goesOn(now, allowance) && (was.effective_to ?? null) !== (allowance.effective_to ?? null);
  });

export const sameLater = (a: Salary, b: Salary) => JSON.stringify(a.later) === JSON.stringify(b.later);

/** Dates with something to say: a change of allowances alone has its own item for them, and an empty one for itself. */
export const laterShown = (later: readonly LaterSalary[]) => later.filter(({ amounts }) => amounts.length > 0);

/** What decides the last paid day of a month: his last working day, and his contracts. */
export interface Terms {
  lastDay: string | null;
  /** The day he joined, where it is known. */
  hired?: string | null;
  contracts: ReadonlyArray<{ id: string; start_date: string; end_date?: string | null; created_at: string }>;
}

/** Why a changed amount is not what a month pays, and since when. */
type Why = { kind: 'entered' | 'ended' | 'contract' | 'gone'; date: string };

const monthDays = (month: string) => ({ first: `${month}-01`, last: addDays(`${shiftMonth(month, 1)}-01`, -1) });

/** The contract a month pays, and its last paid day (`people::payroll::employees_for_period`); null = nothing is paid then. */
function paidBy({ lastDay, contracts }: Terms, month: string): { id: string; start: string; day: string } | null {
  const { first, last } = monthDays(month);
  if (lastDay && lastDay < first) return null;
  const running = contracts.filter((one) => one.start_date <= last && (!one.end_date || one.end_date >= first));
  const paying = running.sort((a, b) => b.start_date.localeCompare(a.start_date) || b.created_at.localeCompare(a.created_at))[0];
  if (!paying) return null;
  const day = [last, lastDay, paying.end_date].reduce<string>((least, one) => (one && one < least ? one : least), last);
  return { id: paying.id, start: paying.start_date, day };
}

const LATER_PART = { basic_salary: 'BASIC_SALARY', housing_allowance: 'HOUSING_ALLOWANCE', other_allowances: 'OTHER_ALLOWANCES' } as const;

/**
 * Null = the month pays the new amount of this part: it is in force on the last paid day. An amount entered for a later date wins
 * from that date on, for its own part only (`pay_changes::carried`); an allowance is paid until its own last day.
 */
function whyNot(salary: Salary, { key, allowance }: Part, terms: Terms, month: string): Why | null {
  const paying = paidBy(terms, month);
  if (!paying) {
    const ends = [terms.lastDay, terms.contracts.find(({ id }) => id === salary.contract_id)?.end_date].filter((one): one is string => !!one).sort();
    return { kind: 'gone', date: ends[0] ?? salary.on };
  }
  if (paying.day < salary.on) return { kind: 'contract', date: paying.start };
  if (allowance) {
    if (!allowance.effective_to || allowance.effective_to >= paying.day) return null;
    // It may go on with an amount of a later date (q978-4).
    const other = salary.later.filter(({ effective_from, amounts }) => effective_from <= paying.day && amounts.some((one) => one.code === allowance.code && one.amount > 0));
    return other.length > 0 ? { kind: 'entered', date: other.at(-1)!.effective_from } : { kind: 'ended', date: allowance.effective_to };
  }
  if (paying.id !== salary.contract_id) return { kind: 'contract', date: paying.start };
  const part = LATER_PART[key as keyof typeof LATER_PART];
  const entered = salary.later.filter(({ kind, effective_from, amounts }) => kind === 'SALARY_CHANGE' && effective_from <= paying.day && amounts.some((one) => one.part === part));
  return entered.length > 0 ? { kind: 'entered', date: entered.at(-1)!.effective_from } : null;
}

/** The run as far as its rule for a salary change inside its month goes; a run from before the choice pays the whole month. */
type OfRun = Pick<PayrollRun, 'month' | 'day_rules'>;
const paysFromItsDay = ({ day_rules }: OfRun) => day_rules?.salary_change_in_month === 'FROM_ITS_DAY';

/** In force on a day of the month that is paid, though perhaps not on the last one. */
function onSomeDay(salary: Salary, { key, allowance }: Part, terms: Terms, month: string): boolean {
  const { first } = monthDays(month);
  const last = paidBy(terms, month)?.day;
  for (let day = salary.on > first ? salary.on : first; last && day <= last; day = addDays(day, 1)) {
    const running = terms.contracts.filter((one) => one.start_date <= day && (!one.end_date || one.end_date >= day));
    const paying = running.sort((a, b) => b.start_date.localeCompare(a.start_date) || b.created_at.localeCompare(a.created_at))[0];
    // A day without a contract is paid at the pay of the month's last day, which is the answer of `whyNot`.
    if (!paying) continue;
    if (allowance) {
      if (!allowance.effective_to || allowance.effective_to >= day) return true;
      continue;
    }
    const part = LATER_PART[key as keyof typeof LATER_PART];
    const entered = salary.later.some(({ kind, effective_from, amounts }) => kind === 'SALARY_CHANGE' && effective_from <= day && amounts.some((one) => one.part === part));
    if (paying.id === salary.contract_id && !entered) return true;
  }
  return false;
}

/**
 * Whether a month pays the new amount. `maybe`: only some of its days have it, and a month pays them by themselves where its run pays a
 * change from its day. That is known for this run alone; of other months the web does not know it, and says no more than that.
 */
export type Reach = 'yes' | 'maybe' | 'no';
function reach(salary: Salary, part: Part, terms: Terms, month: string, run: OfRun): Reach {
  const whole = month === run.month && !paysFromItsDay(run);
  // From a 31st on, the days before it can be all that a month of 30 days pays (B3).
  if (!whyNot(salary, part, terms, month)) return !whole && salary.on === `${month}-31` ? 'maybe' : 'yes';
  if (whole) return 'no';
  return onSomeDay(salary, part, terms, month) ? 'maybe' : 'no';
}

/** A sentence of `editSalary.effect.*`; `parts` are named where it is shown. */
export interface EffectLine {
  key: string;
  parts?: PartKey[];
  month?: string;
  date?: string;
}

/** The parts by what is said of them, in the order of the form. */
function grouped<T>(items: ReadonlyArray<readonly [PartKey, T]>): Array<[PartKey[], T]> {
  const groups = new Map<string, [PartKey[], T]>();
  for (const [key, value] of items) {
    const id = JSON.stringify(value);
    const group = groups.get(id);
    if (group) group[0].push(key);
    else groups.set(id, [[key], value]);
  }
  return [...groups.values()];
}

export const changedParts = (parts: readonly NewPart[]) => parts.filter(({ amount, next }) => next !== amount);

/** Whether this run pays anything of the change; perhaps, while his contracts are not known. */
export function countsInRun(salary: Salary, parts: readonly NewPart[], run: OfRun, terms: Terms | null | undefined): Reach {
  if (run.month < monthOf(salary.on)) return 'no';
  if (!terms) return 'maybe';
  const all = changedParts(parts).map((part) => reach(salary, part, terms, run.month, run));
  return all.includes('yes') ? 'yes' : all.includes('maybe') ? 'maybe' : 'no';
}

/**
 * What happens to the days of this run's month before the date: `whole`, they are paid at the new pay as well; `daysBefore`, at the
 * old one. Null where there is nothing to say: another month, no paid day before the date, or a run that pays nothing of the change.
 * Null as well when a day before it has no contract: it is paid at the new pay, whatever the others are paid at (B4).
 */
export function beforeTheDate(salary: Salary, parts: readonly NewPart[], run: OfRun, terms: Terms | null | undefined): 'whole' | 'daysBefore' | null {
  const contract = terms?.contracts.find(({ id }) => id === salary.contract_id);
  if (!terms || !contract || run.month !== monthOf(salary.on) || countsInRun(salary, parts, run, terms) === 'no') return null;
  const first = [monthDays(run.month).first, contract.start_date, terms.hired ?? ''].reduce((last, one) => (one > last ? one : last));
  if (salary.on <= first) return null;
  const begin = [monthDays(run.month).first, terms.hired ?? ''].reduce((last, one) => (one > last ? one : last));
  for (let day = begin; day < salary.on; day = addDays(day, 1)) if (!terms.contracts.some((one) => one.start_date <= day && (!one.end_date || one.end_date >= day))) return null;
  return paysFromItsDay(run) ? 'daysBefore' : 'whole';
}

/**
 * What the change does to the months, each changed amount by itself: which month is the first paid with it, which amounts no month
 * pays, and what of it this run pays. `terms` null = they could not be read, and nothing is claimed.
 */
export function effectsOf(salary: Salary, parts: readonly NewPart[], run: OfRun & Pick<PayrollRun, 'status'>, terms: Terms | null): EffectLine[] {
  const changed = changedParts(parts);
  const start = monthOf(salary.on);
  const calculate = { key: run.status === 'DRAFT' ? 'draft' : 'calculate' };
  if (changed.length === 0) return [{ key: 'nothing' }];
  if (!terms) return [{ key: 'unsure' }, ...(run.month < start ? [{ key: 'notThis' }] : run.status === 'DRAFT' ? [] : [{ key: 'calculateAnyway' }])];

  // After the last date that is recorded every month is paid as the one before it.
  const dates = [salary.on, terms.lastDay, ...salary.later.map((one) => one.effective_from), ...terms.contracts.flatMap((one) => [one.start_date, one.end_date])];
  const end = shiftMonth(monthOf(dates.reduce<string>((last, one) => (one && one > last ? one : last), salary.on)), 1);
  /** The first month that pays the part, or that may pay it for some days. */
  const firstOf = (part: Part): { month: string; sure: boolean } | null => {
    for (let month = start; month <= end; month = shiftMonth(month, 1)) {
      const found = reach(salary, part, terms, month, run);
      if (found !== 'no') return { month, sure: found === 'yes' };
    }
    return null;
  };
  const first = changed.map((part) => [part.key, firstOf(part)] as const);
  const here = run.month >= start ? changed.map((part) => [part.key, reach(salary, part, terms, run.month, run), whyNot(salary, part, terms, run.month)] as const) : [];
  const inRun = here.flatMap(([key, found]) => (found === 'yes' ? [key] : []));
  const whole = inRun.length === changed.length;

  const lines: EffectLine[] = [];
  const months = grouped(first);
  if (months.length === 1 && months[0]![1]?.sure) {
    const { month } = months[0]![1];
    lines.push({ key: month === run.month ? 'same' : whole && month < run.month ? 'before' : 'after', month });
  } else {
    for (const [keys, found] of months) if (found) lines.push({ key: found.sure ? 'firstFor' : 'someDays', parts: keys, month: found.month });
    const never = changed.flatMap((part) => (first.some(([key, found]) => key === part.key && !found) ? [[part.key, whyNot(salary, part, terms, start)!] as const] : []));
    for (const [keys, why] of grouped(never)) lines.push({ key: `never.${why.kind}`, parts: keys, date: why.date });
  }
  if (run.month < start) return [...lines, { key: 'notThis' }];
  if (inRun.length > 0 && !lines.some(({ key }) => key === 'same' || key === 'before')) lines.push({ key: 'inRun', parts: inRun });
  const some = here.flatMap(([key, found]) => (found === 'maybe' ? [key] : []));
  const unsaid = some.filter((key) => !first.some(([one, found]) => one === key && found?.month === run.month));
  if (unsaid.length > 0) lines.push({ key: 'someDays', parts: unsaid, month: run.month });
  // An amount that no month pays was said already.
  const waiting = here.flatMap(([key, found, why]) => (found === 'no' && why && first.some(([one, of]) => one === key && of) ? [[key, why] as const] : []));
  for (const [keys, why] of grouped(waiting)) lines.push({ key: `notInRun.${why.kind}`, parts: keys, date: why.date });
  if (inRun.length > 0) return [...lines, calculate];
  const again = run.status === 'DRAFT' ? [] : [{ key: 'calculateAnyway' }];
  return some.length > 0 ? [...lines, ...again] : [...lines, { key: 'runSame' }, ...again];
}

/** The same without a run, from his file: which month is the first paid with it, and nothing of a run. */
export const effectsOfMonths = (salary: Salary, parts: readonly NewPart[], terms: Terms | null): EffectLine[] =>
  effectsOf(salary, parts, { month: shiftMonth(monthOf(salary.on), -1), day_rules: undefined, status: 'DRAFT' }, terms).filter(({ key }) => key !== 'notThis');

export type FieldKey = PartKey | 'effective_from' | 'reason' | 'keep_later_changes';

/** A sentence of `editSalary.*` with its values; `month` and `status` are put into words where it is shown. */
export interface Said {
  key: string;
  month?: string;
  status?: string;
  /** Several of them, each with its way to the correction of the payslip. */
  months?: string[];
}

export interface Refusal {
  fields: Partial<Record<FieldKey, Said>>;
  message: Said | null;
  /** The pay is not the one the form shows any more: it is read again. */
  reread: boolean;
}

const DATE_CODES: readonly string[] = ['NO_CONTRACT', 'BEFORE_CONTRACT_START', 'CONTRACT_ENDED', 'AFTER_LAST_WORKING_DAY'];
/** Why what closed months owe is not worked out. */
const PAST_CODES: readonly string[] = ['TOO_MANY_CLOSED_MONTHS', 'LAST_MONTH_CLOSED', 'FORMULA_STOPPED', 'NOT_IN_RUN', 'CHANGED_DAY_UNKNOWN', 'TOO_MANY_CORRECTIONS'];
/** Sent, but not locked yet: its month can neither be paid again nor corrected. */
const SENT: readonly string[] = ['REVIEWED', 'APPROVED'];
const OWN_AMOUNTS: readonly string[] = ['basic_salary', 'housing_allowance', 'other_allowances'];

/** Why the server refused a date or a change, in our words; null = nothing we know, the general message says it. */
export function refusalOf(failure: ApiFailure, sent: readonly PartKey[] = []): Refusal | null {
  if (failure.code === 'NOT_FOUND') return { fields: {}, message: { key: 'refused.notFound' }, reread: false };
  const fields: Refusal['fields'] = {};
  let message: Said | null = null;
  let reread = false;
  for (const { field, code } of failure.details) {
    const at = /^allowances\[(\d+)\]\.(\w+)$/.exec(field);
    if (field === 'effective_from' && code === 'MONTH_CLOSED') {
      const closed = failure.details.find((detail) => detail.field.startsWith('closed_month:'));
      fields.effective_from = closed ? { key: SENT.includes(closed.code) ? 'date.sent' : 'date.closed', month: closed.field.slice('closed_month:'.length), status: closed.code } : { key: 'date.closedSomewhere' };
    } else if (field === 'effective_from' && PAST_CODES.includes(code)) {
      const month = closedMonths(failure)[0];
      // A sentence about a month needs the month.
      const named = !['TOO_MANY_CLOSED_MONTHS', 'LAST_MONTH_CLOSED'].includes(code);
      fields.effective_from = named && !month ? { key: 'date.cannotCount' } : { key: `date.${code}`, month };
    } else if (field === 'effective_from') fields.effective_from = { key: DATE_CODES.includes(code) ? `date.${code}` : 'date.invalid' };
    else if (field === 'reason') fields.reason = { key: 'reasonLength' };
    else if (OWN_AMOUNTS.includes(field)) fields[field as PartKey] = { key: 'amount' };
    else if (at?.[2] === 'amount' && sent[Number(at[1])]) fields[sent[Number(at[1])]!] = { key: 'amount' };
    else if (at || field === 'allowances' || field === 'expected_version') reread = true;
    else if (field === 'keep_later_changes') {
      fields.keep_later_changes = { key: 'later.confirm' };
      reread = true;
    } else if (field === 'salary' && code === 'LOWERED_IN_CLOSED_MONTH') message = { key: 'refused.lowered', months: closedMonths(failure) };
    else if (field === 'salary') message = { key: 'unchanged' };
    else if (field === 'employee_id' && code === 'OWN_RECORD') message = { key: 'refused.own' };
    else if (code === 'PAYROLL_BUSY') message = { key: 'refused.busy' };
  }
  return message || reread || Object.keys(fields).length > 0 ? { fields, message, reread } : null;
}
