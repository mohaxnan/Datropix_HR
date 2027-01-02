import { addDays } from '@datropix/date-utils';
import { describe, expect, it } from 'vitest';
import { type PayrollDb, createPayrollDb } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { changeSalary, payOn, salariesOf, salaryOn } from '@/mocks/salaryChangeMock';
import { shiftMonth } from '@/modules/leave/leaveModel';
import type { Contract } from '@/modules/people/peopleTypes';
import type { PayComponent, PayrollRun } from '../../payrollTypes';
import { type EffectLine, type PartKey, type Typed, changedParts, countsInRun, effectsOf, newParts, partsOf, toInput } from './salaryModel';

// What the form says about the months, against what the months pay before and after the change (q978, B1). The months are
// paid by a port of the server that shares nothing with the form: `people::payroll::employees_for_period` (the contract and
// the day its pay is read on) and `payroll::components::recurring_on`. The records are made by the mock of `pay_changes.rs`.

const CASES = 6_000;
const START = '2027-01';
const MONTHS = Array.from({ length: 14 }, (_, index) => shiftMonth(START, index));
const DAYS = ['2027-01-01', '2027-01-11', '2027-01-31', '2027-02-01', '2027-02-10', '2027-02-15', '2027-02-28', '2027-03-01', '2027-03-20', '2027-04-01', '2027-05-05', '2027-06-30'];
const CODES = ['TRANSPORT', 'PHONE'];
const OWN = ['basic_salary', 'housing_allowance', 'other_allowances'] as const;

/** Repeatable dice (mulberry32). */
function dice(seed: number) {
  let state = seed;
  const next = () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4_294_967_296;
  };
  const below = (n: number) => Math.floor(next() * n);
  return { below, one: <T,>(items: readonly T[]) => items[below(items.length)]!, chance: (part: number) => next() < part };
}
type Dice = ReturnType<typeof dice>;

/** Halalas a month pays for each part; a month that pays him nothing is empty. */
function monthPay(db: PayrollDb, id: string, month: string): Map<string, number> {
  const pay = new Map<string, number>();
  const [from, to] = [`${month}-01`, addDays(`${shiftMonth(month, 1)}-01`, -1)];
  const person = db.people.employees.find((one) => one.id === id)! as { end_date?: string | null };
  if (person.end_date && person.end_date < from) return pay;
  // ORDER BY start_date DESC, created_at DESC LIMIT 1 of the contracts that touch the period.
  let contract: Contract | null = null;
  for (const one of db.people.contracts.get(id)!) {
    if (one.start_date > to || (one.end_date && one.end_date < from)) continue;
    if (!contract || one.start_date > contract.start_date || (one.start_date === contract.start_date && one.created_at > contract.created_at)) contract = one;
  }
  if (!contract) return pay;
  // LEAST(e.end_date, c.end_date, period_end)
  let day = to;
  if (person.end_date && person.end_date < day) day = person.end_date;
  if (contract.end_date && contract.end_date < day) day = contract.end_date;
  const own = payOn(db.people, contract, day);
  for (const part of OWN) pay.set(part, own[part]);
  for (const one of db.components) {
    if (one.employee_id === id && one.effective_from <= day && (!one.effective_to || one.effective_to >= day)) pay.set(`allowance:${one.code}`, (pay.get(`allowance:${one.code}`) ?? 0) + one.amount);
  }
  return pay;
}

/** The same of every paid day of the month, in order: what a run pays that pays a change from its day (`earlier_pay.rs`, `pay_on`). Days without a contract are empty. */
function monthDays(db: PayrollDb, id: string, month: string): Array<Map<string, number>> {
  const days: Array<Map<string, number>> = [];
  const [from, to] = [`${month}-01`, addDays(`${shiftMonth(month, 1)}-01`, -1)];
  const person = db.people.employees.find((one) => one.id === id)! as { end_date?: string | null };
  if (person.end_date && person.end_date < from) return days;
  // ORDER BY start_date DESC, created_at DESC LIMIT 1 of the contracts that touch the period.
  let contract: Contract | null = null;
  for (const one of db.people.contracts.get(id)!) {
    if (one.start_date > to || (one.end_date && one.end_date < from)) continue;
    if (!contract || one.start_date > contract.start_date || (one.start_date === contract.start_date && one.created_at > contract.created_at)) contract = one;
  }
  if (!contract) return days;
  // LEAST(e.end_date, c.end_date, period_end)
  let last = to;
  if (person.end_date && person.end_date < last) last = person.end_date;
  if (contract.end_date && contract.end_date < last) last = contract.end_date;
  for (let day = from; day <= last; day = addDays(day, 1)) {
    const pay = new Map<string, number>();
    days.push(pay);
    let paying: Contract | null = null;
    for (const one of db.people.contracts.get(id)!) {
      if (one.start_date > day || (one.end_date && one.end_date < day)) continue;
      if (!paying || one.start_date > paying.start_date || (one.start_date === paying.start_date && one.created_at > paying.created_at)) paying = one;
    }
    if (!paying) continue;
    const own = payOn(db.people, paying, day);
    for (const part of OWN) pay.set(part, own[part]);
    for (const one of db.components) {
      if (one.employee_id === id && one.effective_from <= day && (!one.effective_to || one.effective_to >= day)) pay.set(`allowance:${one.code}`, (pay.get(`allowance:${one.code}`) ?? 0) + one.amount);
    }
  }
  return days;
}

function person(random: Dice) {
  const people = createPeopleDb({ count: 1 });
  const db = createPayrollDb({ people });
  db.runs.length = 0;
  db.payslips.clear();
  db.components.length = 0;
  delete db.myEmployeeId;
  const him = people.employees[0]!;
  const id = him.id;
  const base = people.contracts.get(id)![0]!;
  const contract = (no: number, start_date: string, end_date: string | null): Contract => ({ ...base, id: `c-${no}`, start_date, end_date, created_at: `2020-01-0${no}T00:00:00Z`, basic_salary: random.one([800_000, 850_000]), pay_is_dated: false });
  const shape = random.below(5);
  const cut = random.one(DAYS.slice(4));
  const contracts =
    shape < 2
      ? [contract(1, '2020-01-05', null)]
      : shape === 2
        ? [contract(1, '2020-01-05', cut)]
        : shape === 3
          ? // A renewal, straight after it or after a gap.
            [contract(1, '2020-01-05', cut), contract(2, addDays(cut, random.one([1, 1, 20])), random.one([null, '2027-12-31']))]
          : // One that began later and may end while the older one goes on.
            [contract(1, '2020-01-05', null), contract(2, cut, random.one([null, addDays(cut, 40)]))];
  people.contracts.set(id, contracts);
  (him as { end_date?: string | null }).end_date = random.chance(0.25) ? random.one([...DAYS.slice(6), '2027-04-18']) : null;
  for (const [index, code] of CODES.entries()) {
    // One after the other, each with a begin and perhaps an end.
    let from = random.one(['2020-01-05', '2020-01-05', ...DAYS.slice(1, 6)]);
    for (let no = 0; no < 1 + random.below(2); no++) {
      const last = random.chance(0.5) ? addDays(from, random.one([3, 20, 45, 2_600])) : null;
      db.components.push({ id: `a-${index}-${no}`, employee_id: id, code, name_ar: code, name_en: code, amount: random.one([30_000, 50_000]), effective_from: from, effective_to: last, created_at: '2020-01-01T00:00:00Z' } as PayComponent);
      if (!last) break;
      from = addDays(last, random.one([1, 12]));
    }
  }
  return { db, id };
}

const AMOUNTS = ['0', '300', '8,000.00', '8500', '9000'];
/** A change on a day, over the pay of that day; null = the server refuses the day. */
function typedOn(random: Dice, db: PayrollDb, id: string) {
  const on = random.one(DAYS);
  try {
    const salary = salaryOn(db, id, on);
    const typed: Partial<Record<PartKey, string>> = {};
    for (const { key } of partsOf(salary)) if (random.chance(0.4)) typed[key] = random.one(AMOUNTS);
    const parts = newParts(salary, typed as Typed);
    return changedParts(parts).length > 0 ? { salary, parts } : null;
  } catch {
    return null;
  }
}

/** What the sentences say of each changed part: the first month paid with it (null = none, with a question mark = perhaps some days of it), and whether this run pays it. */
function read(lines: readonly EffectLine[], changed: readonly PartKey[], run: string) {
  const first = new Map<PartKey, string | null>();
  const inRun = new Map<PartKey, boolean | 'maybe'>();
  const say = <T,>(into: Map<PartKey, T>, keys: readonly PartKey[], value: T) => {
    for (const key of keys) {
      if (into.has(key) && into.get(key) !== value) throw new Error(`said twice: ${key} ${JSON.stringify(lines)}`);
      into.set(key, value);
    }
  };
  for (const { key, parts = [], month } of lines) {
    if (key === 'same' || key === 'before') say(inRun, changed, true);
    if (key === 'same') expect(month).toBe(run);
    if (key === 'same' || key === 'before' || key === 'after') say(first, changed, month!);
    else if (key === 'firstFor') say(first, parts, month!);
    else if (key === 'someDays') {
      for (const part of parts) if (!first.has(part)) first.set(part, `${month}?`);
      if (month === run) say(inRun, parts, 'maybe');
    } else if (key.startsWith('never.')) {
      say(first, parts, null);
      say(inRun, parts, false);
    } else if (key === 'inRun') say(inRun, parts, true);
    else if (key.startsWith('notInRun.')) say(inRun, parts, false);
    else if (key === 'notThis' || key === 'runSame') say(inRun, changed, false);
  }
  return { first, inRun };
}

describe('the sentences about the months agree with what the months pay', () => {
  it(`${CASES} generated changes: contracts, his last day, allowances with a begin and an end, earlier changes`, () => {
    const seen = new Map<string, number>();
    let checked = 0;
    for (let seed = 1; checked < CASES; seed++) {
      const random = dice(seed);
      const { db, id } = person(random);
      for (let step = 0; step < 4; step++) {
        const change = typedOn(random, db, id);
        if (!change) continue;
        const { salary, parts } = change;
        const changed = changedParts(parts).map(({ key }) => key);
        const him = db.people.employees[0]! as { end_date?: string | null };
        const terms = { lastDay: him.end_date ?? null, contracts: db.people.contracts.get(id)! };
        const run = { month: random.one(MONTHS.slice(0, 7)), status: random.one(['DRAFT', 'CALCULATED'] as const), day_rules: { salary_change_in_month: random.one([undefined, 'WHOLE_MONTH', 'FROM_ITS_DAY']) } as PayrollRun['day_rules'] };
        const fromItsDay = run.day_rules!.salary_change_in_month === 'FROM_ITS_DAY';
        const lines = effectsOf(salary, parts, run, terms);
        const counts = countsInRun(salary, parts, run, terms);

        const before = MONTHS.map((month) => monthPay(db, id, month));
        const daysBefore = MONTHS.map((month) => monthDays(db, id, month));
        changeSalary(db, id, toInput(salary, parts, 'سبب', true));
        const after = MONTHS.map((month) => monthPay(db, id, month));
        const daysAfter = MONTHS.map((month) => monthDays(db, id, month));
        const pays = (key: PartKey, at: number) => (before[at]!.get(key) ?? 0) !== (after[at]!.get(key) ?? 0);
        const someDay = (key: PartKey, at: number) => daysBefore[at]!.some((pay, day) => (pay.get(key) ?? 0) !== (daysAfter[at]![day]!.get(key) ?? 0));
        // The rule is known for this run only; a day that is paid apart in another month is a "perhaps".
        // From a 31st on, the 30 days before it can be all that the month pays.
        const apart = (at: number) => MONTHS[at] !== run.month || fromItsDay;
        const reached = (key: PartKey, at: number) => (pays(key, at) ? (apart(at) && salary.on === `${MONTHS[at]}-31` ? 'maybe' : true) : someDay(key, at) && apart(at) ? 'maybe' : false);
        const first = new Map(
          changed.map((key) => {
            const at = MONTHS.findIndex((_, index) => reached(key, index) !== false);
            return [key, at < 0 ? null : reached(key, at) === true ? MONTHS[at]! : `${MONTHS[at]!}?`];
          }),
        );
        const inRun = new Map(changed.map((key) => [key, reached(key, MONTHS.indexOf(run.month))]));

        const context = `seed ${seed}.${step} from ${salary.on}, run ${run.month}: ${JSON.stringify(lines)} later ${JSON.stringify(salary.later)} terms ${JSON.stringify(terms.contracts.map((one) => [one.id, one.start_date, one.end_date]))} ${terms.lastDay}`;
        const said = read(lines, changed, run.month);
        expect(Object.fromEntries(said.first), context).toEqual(Object.fromEntries(first));
        expect(Object.fromEntries(said.inRun), context).toEqual(Object.fromEntries(inRun));
        const all = [...inRun.values()];
        expect(counts, context).toBe(all.includes(true) ? 'yes' : all.includes('maybe') ? 'maybe' : 'no');
        // A part the change does not touch is never moved by it.
        for (const { key } of partsOf(salary)) if (!changed.includes(key)) expect(MONTHS.some((_, at) => pays(key, at) || someDay(key, at)), `${key} ${context}`).toBe(false);
        for (const { key } of lines) seen.set(key, (seen.get(key) ?? 0) + 1);
        checked++;
      }
      salariesOf(db.people).rows.clear();
    }
    // Every sentence was needed, so every one was checked.
    const all = ['same', 'before', 'after', 'firstFor', 'someDays', 'never.entered', 'never.ended', 'never.contract', 'inRun', 'notInRun.entered', 'notInRun.ended', 'notInRun.contract', 'notInRun.gone', 'notThis', 'runSame', 'calculate', 'calculateAnyway', 'draft'];
    expect(all.filter((key) => !seen.get(key))).toEqual([]);
    expect([...seen.keys()].filter((key) => !all.includes(key) && key !== 'never.gone')).toEqual([]);
  }, 60_000);
});
