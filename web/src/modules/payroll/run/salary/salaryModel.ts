import { addDays } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import { readUnits } from '@/lib/numbers';
import { closedMonths } from './pastModel';
import type { LaterSalary, PastNotPaid, Salary, SalaryChangeInput, SalaryChangeKind } from './salaryApi';

// What HR types about a salary (T-0278 S6). Whole halalas only. What a run or a month pays of it is the server's alone: it is said
// where the server worked it out for this very change, and never predicted here (#1097).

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
export function toInput(salary: Salary, parts: readonly NewPart[], reason: string, keepLater: boolean, { kind = null, past = null }: { kind?: SalaryChangeKind | null; past?: PastNotPaid | null } = {}): SalaryChangeInput {
  const next = (key: PartKey) => parts.find((part) => part.key === key)?.next ?? 0;
  return {
    effective_from: salary.on,
    ...(kind ? { kind } : {}),
    ...(past ? { past_not_paid: past } : {}),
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

export const changedParts = (parts: readonly NewPart[]) => parts.filter(({ amount, next }) => next !== amount);

export type FieldKey = PartKey | 'effective_from' | 'reason' | 'past_reason' | 'keep_later_changes';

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
/** Of a correction, and of a raise whose closed months are not paid. */
const KIND_CODES: Readonly<Record<string, string>> = { CORRECTION_SCHEDULED: 'kind.scheduled', NOT_FIRST_OPEN_DAY: 'notPaid.moved' };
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
    } else if (field === 'effective_from' && KIND_CODES[code]) fields.effective_from = { key: KIND_CODES[code] };
    else if (field === 'past_not_paid.reason') fields.past_reason = { key: 'notPaid.reasonLength' };
    else if (field === 'past_not_paid' || field === 'past_not_paid.agreed_from') fields.effective_from = { key: code === 'BEFORE_CONTRACT_START' ? 'date.BEFORE_CONTRACT_START' : 'notPaid.noClosedMonth' };
    else if (field === 'effective_from') fields.effective_from = { key: DATE_CODES.includes(code) ? `date.${code}` : 'date.invalid' };
    else if (field === 'reason') fields.reason = { key: 'reasonLength' };
    else if (OWN_AMOUNTS.includes(field)) fields[field as PartKey] = { key: code === 'ITEM_OFF' ? 'housingOff' : 'amount' };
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
