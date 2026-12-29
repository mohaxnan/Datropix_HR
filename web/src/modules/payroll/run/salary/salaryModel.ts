import type { ApiFailure } from '@/lib/apiResult';
import { readUnits } from '@/lib/numbers';
import { monthOf } from '@/modules/leave/leaveModel';
import type { PayrollRun } from '../../payrollTypes';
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
  const halalas = readUnits(text, { decimals: 2, digits: 10 });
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

export const isChanged = (parts: readonly NewPart[]) => parts.some(({ amount, next }) => next !== amount);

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

/** Allowances that are still paid, but until another day: one that was taken away and given back has no end (q970-14). */
export const movedEnds = (before: Salary, now: Salary): Part[] =>
  partsOf(now).filter(({ key, allowance }) => {
    const was = partsOf(before).find((part) => part.key === key)?.allowance;
    return !!was && !!allowance && (was.effective_to ?? null) !== (allowance.effective_to ?? null);
  });

export const sameLater = (a: Salary, b: Salary) => JSON.stringify(a.later) === JSON.stringify(b.later);

/** Dates with something to say: a change of allowances alone has its own item for them, and an empty one for itself. */
export const laterShown = (later: readonly LaterSalary[]) => later.filter(({ amounts }) => amounts.length > 0);

export interface Effect {
  month: string;
  /** Where the first month of the new pay stands to the run the form was opened from. */
  run: 'same' | 'after' | 'before';
  /** A later date in that very month: what was entered for it is in force on the last day, so it pays the month. */
  overriddenOn: string | null;
}

export function effectOf(salary: Salary, run: Pick<PayrollRun, 'month'>): Effect {
  const month = monthOf(salary.on);
  const later = laterShown(salary.later).filter(({ effective_from }) => monthOf(effective_from) === month);
  return { month, run: month === run.month ? 'same' : month > run.month ? 'after' : 'before', overriddenOn: later.at(-1)?.effective_from ?? null };
}

export type FieldKey = PartKey | 'effective_from' | 'reason' | 'keep_later_changes';

/** A sentence of `editSalary.*` with its values; `month` and `status` are put into words where it is shown. */
export interface Said {
  key: string;
  month?: string;
  status?: string;
}

export interface Refusal {
  fields: Partial<Record<FieldKey, Said>>;
  message: Said | null;
  /** The pay is not the one the form shows any more: it is read again. */
  reread: boolean;
}

const DATE_CODES: readonly string[] = ['NO_CONTRACT', 'BEFORE_CONTRACT_START', 'CONTRACT_ENDED', 'AFTER_LAST_WORKING_DAY'];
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
      fields.effective_from = closed ? { key: 'date.closed', month: closed.field.slice('closed_month:'.length), status: closed.code } : { key: 'date.closedSomewhere' };
    } else if (field === 'effective_from') fields.effective_from = { key: DATE_CODES.includes(code) ? `date.${code}` : 'date.invalid' };
    else if (field === 'reason') fields.reason = { key: 'reasonLength' };
    else if (OWN_AMOUNTS.includes(field)) fields[field as PartKey] = { key: 'amount' };
    else if (at?.[2] === 'amount' && sent[Number(at[1])]) fields[sent[Number(at[1])]!] = { key: 'amount' };
    else if (at || field === 'allowances' || field === 'expected_version') reread = true;
    else if (field === 'keep_later_changes') {
      fields.keep_later_changes = { key: 'later.confirm' };
      reread = true;
    } else if (field === 'salary') message = { key: 'unchanged' };
    else if (field === 'employee_id' && code === 'OWN_RECORD') message = { key: 'refused.own' };
    else if (code === 'PAYROLL_BUSY') message = { key: 'refused.busy' };
  }
  return message || reread || Object.keys(fields).length > 0 ? { fields, message, reread } : null;
}
