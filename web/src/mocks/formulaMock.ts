import { http, HttpResponse, type RequestHandler } from 'msw';
import { type FormulaPart, type FormulaProblem, type FormulaWords, type Vocabulary, problemsOf } from '@/modules/payroll/formula/formulaModel';
import type { FormulaCheckInput, PayItem, PayItemKind, PayItemSetting, PayItemSettingInput, PayLine, PayrollRun, Payslip } from '@/modules/payroll/payrollTypes';
import { type AdditionWays, START_WAYS, waysInput, waysOf } from '@/modules/payroll/paySettings/items/additionWays';
import type { PayrollDb } from './payrollHandlers';

/**
 * Settings and formulas of the allowances in the payroll mock (T-0280 S3, backend `item_settings.rs` and `formula`),
 * simplified: the four signs and brackets only, in floating point. Synthetic data only.
 */

/** Ready items that no page fills yet: their switch is locked while it is on (`pay_items::SwitchLock`). */
export const lockOf = (code: string, on: boolean) => (on && ['ADD_READY_EXPENSE_CLAIM', 'ADD_READY_BUSINESS_TRIP'].includes(code) ? ('NOT_FILLED' as const) : null);

interface MockSetting {
  version: number;
  calculation: PayItemSetting['calculation'] | null;
  formula: FormulaPart[] | null;
  /** Of housing, which has no row of its own; its version is the one of this. */
  description?: string | null;
  /** Of housing: since when the company has it off. */
  stopped_at?: string | null;
  /** How an addition is paid; null: nothing is stated. */
  ways?: AdditionWays | null;
  /** The switch of a pay group; null: as the company, whose own switch is the name that is stopped. */
  enabled?: boolean | null;
}
/** By the code of the item, then by pay group ('' = the company). */
export type ItemSettingsMock = Map<string, Map<string, MockSetting>>;

type Variable = FormulaWords['variables'][number];
export const VARIABLES: Variable[] = [
  { key: 'FIXED_AMOUNT', name_ar: 'المبلغ المحدد للموظف', name_en: 'Amount entered for the employee', description_ar: null, description_en: null, texts: [] },
  { key: 'BASIC_SALARY', name_ar: 'الراتب الأساسي', name_en: 'Basic salary', description_ar: null, description_en: null, texts: [] },
  { key: 'DAYS_IN_MONTH', name_ar: 'أيام الشهر', name_en: 'Days of the month', description_ar: null, description_en: null, texts: [] },
  { key: 'WORKING_DAYS', name_ar: 'أيام الخدمة في الشهر', name_en: 'Days in service this month', description_ar: null, description_en: null, texts: [] },
  {
    key: 'VACATION_DAYS',
    name_ar: 'أيام إجازة صُرف راتبها مقدمًا',
    name_en: 'Leave days paid ahead',
    description_ar: 'أيام الإجازة التي يُصرف راتبها مقدمًا. قيمتها 0 في المسير العادي: أيام الإجازة السنوية المأخوذة هذا الشهر محسوبة ضمن أيام الخدمة في الشهر.',
    description_en: 'Days of leave whose salary is paid ahead. 0 in an ordinary run: the days of annual leave taken this month are in the days in service.',
    texts: [],
  },
  {
    key: 'DAYS_TYPE',
    name_ar: 'نوع الأيام',
    name_en: 'Kind of days',
    description_ar: 'يحدد هل الراتب لأيام شهر عادي أم لأيام إجازة يُصرف راتبها مقدمًا. في المسير العادي هو دائمًا «أيام عمل»، حتى لمن أخذ إجازة سنوية هذا الشهر.',
    description_en: 'Whether the salary is for the days of an ordinary month or for a leave that is paid ahead. Always "Working days" in an ordinary run, also for somebody on annual leave this month.',
    texts: [
      { value: 'WORKING', name_ar: 'أيام عمل', name_en: 'Working days' },
      { value: 'VACATION', name_ar: 'إجازة صُرف راتبها مقدمًا', name_en: 'Leave paid ahead' },
    ],
  },
  { key: 'HOURS_IN_DAY', name_ar: 'ساعات اليوم', name_en: 'Hours of a day', description_ar: null, description_en: null, texts: [] },
];
/** What stands in the formulas of attendance only: the base of a day or an hour, and the fixed part around it. */
export const variable = (key: Variable['key'], name_ar: string, name_en: string): Variable => ({ key, name_ar, name_en, description_ar: null, description_en: null, texts: [] });
export const FULL_WAGE = variable('FULL_PACKAGE', 'كامل الراتب', 'Full wage');
const OF_ATTENDANCE = [FULL_WAGE, variable('RATE', 'معدل الساعة', 'Rate of the hour'), variable('DAYS', 'عدد الأيام', 'Number of days'), variable('HOURS', 'عدد الساعات', 'Number of hours'), variable('VALUE', 'القيمة', 'Value'), variable('MULTIPLIER', 'المضاعف', 'Multiplier')];
const named = (key: string) => [...VARIABLES, ...OF_ATTENDANCE].find((one) => one.key === key)!;
/** What the whole formula of overtime may name beside the allowances. */
export const OVERTIME_WORDS: Variable[] = ['FULL_PACKAGE', 'BASIC_SALARY', 'DAYS_IN_MONTH', 'HOURS_IN_DAY', 'RATE', 'HOURS'].map(named);
const SIGNS: Record<string, string> = { PLUS: '+', MINUS: '−', TIMES: '×', DIVIDED_BY: '÷', EQUAL: '=', LESS: '<', LESS_OR_EQUAL: '≤', MORE: '>', MORE_OR_EQUAL: '≥' };
type Detail = { field: string; code: string };
export const refused = (status: 400 | 404 | 409, ...details: Detail[]) =>
  HttpResponse.json({ error: { code: { 400: 'VALIDATION_FAILED', 404: 'NOT_FOUND', 409: 'CONFLICT' }[status], message: 'mock', request_id: 'mock-request', details } }, { status });

/** What the salary and housing pay as long as nobody states anything: shown, and never worked out again (`item_rules::built_in`). */
function builtIn(code: string): FormulaPart[] | null {
  const key = { BASIC: 'BASIC_SALARY', HOUSING: 'FIXED_AMOUNT' }[code];
  if (!key) return null;
  const variable = (one: string) => ({ type: 'VARIABLE', key: one }) as FormulaPart;
  const sign = (name: string) => ({ type: 'OPERATOR', name }) as FormulaPart;
  const [open, close, comma] = [{ type: 'OPEN' }, { type: 'CLOSE' }, { type: 'COMMA' }] as [FormulaPart, FormulaPart, FormulaPart];
  return [
    ...[open, variable(key), sign('DIVIDED_BY'), variable('DAYS_IN_MONTH'), close, sign('TIMES'), { type: 'FUNCTION', name: 'IF' } as FormulaPart, open],
    ...[variable('DAYS_TYPE'), sign('EQUAL'), { type: 'TEXT', value: 'VACATION' } as FormulaPart, comma, variable('VACATION_DAYS'), comma, variable('WORKING_DAYS'), close],
  ];
}

const settingOf = (db: PayrollDb, code: string, group: string) => db.payItems.settings.get(code)?.get(group);
/** What is stated for this scope: of the pay group, and of the company where the group says nothing. */
function inForce(db: PayrollDb, code: string, group: string): { calculation: PayItemSetting['calculation']; formula: FormulaPart[] | null } {
  const own = settingOf(db, code, group);
  const stated = own?.calculation ? own : settingOf(db, code, '');
  return { calculation: stated?.calculation ?? 'FIXED_AMOUNT', formula: stated?.formula ?? null };
}
/** What is shown for this scope. */
function effective(db: PayrollDb, code: string, group: string): ReturnType<typeof inForce> {
  const formula = settingOf(db, code, group)?.calculation || settingOf(db, code, '')?.calculation ? null : builtIn(code);
  return formula ? { calculation: 'FORMULA', formula } : inForce(db, code, group);
}
/** How the overtime of this group is paid: what it states, else the company (T-0280 S3o). */
export const overtimeWays = ({ attendance }: PayrollDb['payItems'], group: string): AdditionWays => attendance.get('OVERTIME')?.get(group)?.ways ?? attendance.get('OVERTIME')?.get('')?.ways ?? START_WAYS;
/** The ready additions that are paid by hand until the company says otherwise (`entry_names::READY_ADDITIONS`, S3m-3). */
const STARTS_OUTSIDE: ReadonlySet<string> = new Set(['ADD_READY_BUSINESS_TRIP', 'ADD_READY_EXPENSE_CLAIM']);
/** How an addition is paid in this pay group: what the group states, else what the company states (`entry_ways::Ways`). */
export const waysOfItem = (db: PayrollDb, code: string, group = '') => code === 'OVERTIME' ? overtimeWays(db.payItems, group) : settingOf(db, code, group)?.ways ?? settingOf(db, code, '')?.ways ?? (STARTS_OUTSIDE.has(code) ? { ways: ['OUTSIDE_RUN'], default: 'OUTSIDE_RUN' } : START_WAYS);
export const calculationOf = (db: PayrollDb, code: string) => effective(db, code, '').calculation;

/** As the server: every allowance of the list can have a formula, and of the contract only housing. */
const takesFormula = ({ kind, source, code }: PayItem) => kind === 'ALLOWANCE' && (source !== 'CONTRACT' || code === 'HOUSING');

/** The items whose formula names this one, as the details of IN_FORMULA. */
export function usersOf(db: PayrollDb, code: string): Detail[] {
  const attendance = new Map([...db.payItems.attendance].map(([one, scopes]) => [one, new Map([...scopes].map(([group, { base, formula }]) => [group, { formula: formula ?? base }]))]));
  return [...db.payItems.settings, ...attendance].flatMap(([user, scopes]) =>
    user === code ? [] : [...scopes].flatMap(([group, { formula }]) => (formula?.some((part) => part.type === 'ITEM' && part.code === code) ? [{ field: `formula_of:${user}`, code: group || 'COMPANY' }] : [])),
  );
}

/** The switch is a part of the setting, and so is the description of housing: changing either raises the version. */
export function bumpSetting(db: PayrollDb, code: string, change: Pick<MockSetting, 'description' | 'stopped_at'> = {}) {
  const scopes = db.payItems.settings.get(code) ?? new Map<string, MockSetting>();
  const before = scopes.get('');
  scopes.set('', { calculation: null, formula: null, ...before, ...change, version: (before?.version ?? 0) + 1 });
  db.payItems.settings.set(code, scopes);
}

function circleOf(db: PayrollDb, code: string, parts: readonly FormulaPart[], group: string): string[] | null {
  const walk = (at: string, path: string[]): string[] | null => {
    const formula = at === code ? parts : (effective(db, at, group).formula ?? []);
    for (const part of formula) {
      if (part.type !== 'ITEM' || part.code === at) continue;
      if (part.code === code) return path;
      const found = path.includes(part.code) ? null : walk(part.code, [...path, part.code]);
      if (found) return found;
    }
    return null;
  };
  return walk(code, [code]);
}

const NUMBER = (value: number) => String(Number(value.toFixed(6)));

interface Paid {
  halalas: number;
  formula?: PayLine['formula'];
}
type Stop = NonNullable<Payslip['facts']['formula_stops']>[number];
export const STOPPED = {
  DIVIDED_BY_ZERO: ['المعادلة تقسم على صفر لهذا الموظف.', 'The formula divides by zero for this employee.'],
  BELOW_ZERO: ['نتيجة المعادلة أقل من صفر لهذا الموظف.', 'The result of the formula is below zero for this employee.'],
  USES_STOPPED_ITEM: ['المعادلة تستخدم بندًا توقف حسابه لهذا الموظف.', 'The formula uses a pay item that could not be worked out for this employee.'],
} as const;

type Stopped = keyof typeof STOPPED;
const COMPARE: Record<string, (a: number, b: number) => boolean> = { EQUAL: (a, b) => a === b, LESS: (a, b) => a < b, LESS_OR_EQUAL: (a, b) => a <= b, MORE: (a, b) => a > b, MORE_OR_EQUAL: (a, b) => a >= b };
const rounded = (by: (value: number) => number, value: number, places = 0) => by(Number((value * 10 ** places).toFixed(6))) / 10 ** places;
/** As `formula::work`; a condition is 1 or 0, and both branches of IF are worked out. */
const WORK: Record<string, (...values: number[]) => number> = {
  IF: (condition, yes, no) => (condition ? yes! : no!),
  AND: (...all) => Number(all.every(Boolean)),
  OR: (...all) => Number(all.some(Boolean)),
  NOT: (one) => Number(!one),
  MIN: Math.min,
  MAX: Math.max,
  ROUND: (value, places) => rounded(Math.round, value!, places),
  ROUNDDOWN: (value, places) => rounded(Math.trunc, value!, places),
  ROUNDUP: (value, places) => rounded((one) => Math.sign(one) * Math.ceil(Math.abs(one)), value!, places),
  FLOOR: Math.floor,
  CEIL: Math.ceil,
  ABS: Math.abs,
  MOD: (a, b) => a! % b!,
  SQRT: Math.sqrt,
};

/** The result of a formula without problems; `read` gives the value of a variable or an item, or why there is none. */
export function evaluate(parts: readonly FormulaPart[], read: (part: FormulaPart) => number | Stopped): { value: number; stop: Stopped | null } {
  let next = 0;
  let stop: Stopped | null = null;
  const sign = (...names: string[]) => {
    const part = parts[next];
    return part?.type === 'OPERATOR' && names.includes(part.name) ? part.name : null;
  };
  const single = (): number => {
    if (sign('MINUS')) {
      next += 1;
      return -single();
    }
    const part = parts[next++]!;
    if (part.type === 'OPEN') {
      const value = compared();
      next += 1;
      return value;
    }
    if (part.type === 'NUMBER') return Number(part.value);
    if (part.type === 'BOOLEAN') return Number(part.value);
    if (part.type === 'FUNCTION') {
      const values: number[] = [];
      do {
        next += 1;
        values.push(compared());
      } while (parts[next]?.type === 'COMMA');
      next += 1;
      return WORK[part.name]!(...values);
    }
    const value = read(part);
    if (typeof value === 'number') return value;
    stop ??= value;
    return 0;
  };
  const product = (): number => {
    let value = single();
    for (let name = sign('TIMES', 'DIVIDED_BY'); name; name = sign('TIMES', 'DIVIDED_BY')) {
      next += 1;
      const right = single();
      if (name === 'DIVIDED_BY' && right === 0) stop ??= 'DIVIDED_BY_ZERO';
      value = name === 'TIMES' ? value * right : right === 0 ? 0 : value / right;
    }
    return value;
  };
  const sum = (): number => {
    let value = product();
    for (let name = sign('PLUS', 'MINUS'); name; name = sign('PLUS', 'MINUS')) {
      next += 1;
      value += name === 'PLUS' ? product() : -product();
    }
    return value;
  };
  const compared = (): number => {
    const left = sum();
    const name = sign(...Object.keys(COMPARE));
    if (!name) return left;
    next += 1;
    return Number(COMPARE[name]!(left, sum()));
  };
  return { value: compared(), stop };
}

/** Housing and the allowances of one person in a month: each by its amount or its formula, and those that could not be worked out. */
export function paidAllowances(db: PayrollDb, run: Pick<PayrollRun, 'pay_group_id' | 'period_end'>, contract: { basic_salary: number; housing_allowance: number; other_allowances: number }, entered: ReadonlyMap<string, number>, nameOf: (code: string) => { name_ar: string; name_en: string }) {
  const group = run.pay_group_id ?? '';
  const days = Number(run.period_end.slice(8));
  const done = new Map<string, Paid | keyof typeof STOPPED>();
  const given = new Map([...(contract.housing_allowance > 0 ? [['HOUSING', contract.housing_allowance] as const] : []), ...entered]);
  const contractual: Record<string, number> = { HOUSING: contract.housing_allowance, OTHER: contract.other_allowances };

  function work(code: string): Paid | keyof typeof STOPPED {
    const known = done.get(code);
    if (known) return known;
    const amount = given.get(code) ?? contractual[code] ?? 0;
    const { calculation, formula } = inForce(db, code, group);
    let result: Paid | keyof typeof STOPPED = calculation === 'FORMULA' && formula && given.has(code) ? byFormula(code, amount, formula) : { halalas: amount };
    // What the contract grants is owed: a formula raises housing and never lowers it.
    if (code === 'HOUSING' && typeof result !== 'string' && result.formula && result.halalas < amount) result = { halalas: amount, formula: { ...result.formula, raised_to: amount } };
    done.set(code, result);
    return result;
  }

  function byFormula(code: string, amount: number, parts: readonly FormulaPart[]): Paid | keyof typeof STOPPED {
    const values: NonNullable<PayLine['formula']>['values'] = [];
    const variables: Record<string, number> = { FIXED_AMOUNT: amount / 100, BASIC_SALARY: contract.basic_salary / 100, DAYS_IN_MONTH: days, WORKING_DAYS: days, VACATION_DAYS: 0, HOURS_IN_DAY: 8 };
    const taken = (names: { name_ar: string; name_en: string }, value: number) => {
      if (!values.some(({ name_ar }) => name_ar === names.name_ar)) values.push({ name_ar: names.name_ar, name_en: names.name_en, value: NUMBER(value) });
      return value;
    };
    const { value, stop } = evaluate(parts, (part) => {
      const key = part.type === 'ITEM' && part.code === code ? 'FIXED_AMOUNT' : part.type === 'VARIABLE' ? part.key : null;
      if (key) return taken(VARIABLES.find((one) => one.key === key)!, variables[key] ?? 0);
      const other = part.type === 'ITEM' ? work(part.code) : null;
      if (typeof other === 'string') return 'USES_STOPPED_ITEM';
      return part.type === 'ITEM' ? taken(nameOf(part.code), other ? other.halalas / 100 : 0) : 0;
    });
    const halalas = Math.round(value * 100);
    if (stop) return stop;
    return halalas < 0 ? 'BELOW_ZERO' : { halalas, formula: { sentence: sentence(db, code, parts, nameOf), values } };
  }

  const stops: Stop[] = [];
  const paid = [...given.keys()].flatMap((code) => {
    const result = work(code);
    if (typeof result !== 'string') return [{ code, ...result }];
    stops.push({ code, ...nameOf(code), problem: result, text_ar: STOPPED[result][0], text_en: STOPPED[result][1] });
    return [];
  });
  return { paid, stops };
}

/**
 * The OVERTIME line of a run where the company or the group states a formula, never below `least` (`calc::overtime_at`, `overtime_by`);
 * null: the built-in way. One that cannot be worked out pays the least here, and the mock does not stop the run for it.
 */
export function overtimeByFormula(db: PayrollDb, parts: readonly FormulaPart[], { wage, basic, minutes, least, amountOf, nameOf }: { wage: number; basic: number; minutes: number; least: number; amountOf: (code: string) => number; nameOf: (code: string) => { name_ar: string; name_en: string } }): { amount: number; formula: NonNullable<PayLine['formula']> } {
  const values: NonNullable<PayLine['formula']>['values'] = [];
  const of: Record<string, number> = { FULL_PACKAGE: wage / 100, BASIC_SALARY: basic / 100, DAYS_IN_MONTH: 30, HOURS_IN_DAY: 8, RATE: 1.5, HOURS: minutes / 60 };
  const { value, stop } = evaluate(parts, (part) => {
    const key = part.type === 'VARIABLE' ? part.key : '';
    const names = part.type === 'ITEM' ? nameOf(part.code) : named(key);
    const found = part.type === 'ITEM' ? amountOf(part.code) / 100 : (of[key] ?? 0);
    if (!values.some(({ name_ar }) => name_ar === names.name_ar)) values.push({ name_ar: names.name_ar, name_en: names.name_en, value: NUMBER(found) });
    return found;
  });
  const result = stop ? least : Math.round(value * 100);
  return { amount: Math.max(result, least), formula: { sentence: sentence(db, 'OVERTIME', parts, nameOf), values, ...(result < least ? { raised_to: least } : {}) } };
}

export function sentence(_db: PayrollDb | null, own: string, parts: readonly FormulaPart[], nameOf: (code: string) => { name_ar: string; name_en: string }, more: readonly Variable[] = []) {
  const text = (language: 'name_ar' | 'name_en') =>
    parts.reduce((before, part, at) => {
      const word =
        part.type === 'OPERATOR' ? (SIGNS[part.name] ?? part.name)
        : part.type === 'OPEN' ? '('
        : part.type === 'CLOSE' ? ')'
        : part.type === 'VARIABLE' ? ([...more, ...VARIABLES, ...OF_ATTENDANCE].find(({ key }) => key === part.key)?.[language] ?? part.key)
        : part.type === 'ITEM' ? (part.code === own ? VARIABLES[0]![language] : nameOf(part.code)[language])
        : part.type === 'FUNCTION' ? (part.name === 'IF' && language === 'name_ar' ? 'إذا' : part.name)
        : part.type === 'BOOLEAN' ? (part.value ? { name_ar: 'صحيح', name_en: 'TRUE' } : { name_ar: 'خطأ', name_en: 'FALSE' })[language]
        : part.type === 'TEXT' ? (VARIABLES.flatMap(({ texts }) => texts).find(({ value }) => value === part.value)?.[language] ?? part.value)
        : 'value' in part ? String(part.value)
        : language === 'name_ar' ? '،' : ',';
      return `${before}${at === 0 || part.type === 'CLOSE' || part.type === 'COMMA' || parts[at - 1]!.type === 'OPEN' || parts[at - 1]!.type === 'FUNCTION' ? '' : ' '}${word}`;
    }, '');
  return { ar: text('name_ar'), en: text('name_en') };
}

export function formulaHandlers(db: PayrollDb, itemsOf: (kind: PayItemKind) => PayItem[]): RequestHandler[] {
  const find = (raw: Record<string, unknown>) => itemsOf(String(raw.kind) as PayItemKind).find(({ code }) => code === raw.code);
  const nameOf = (code: string) => {
    const item = itemsOf('ALLOWANCE').find((one) => one.code === code);
    return { name_ar: item?.name_ar ?? code, name_en: item?.name_en ?? item?.name_ar ?? code };
  };
  const words = (item: PayItem): FormulaWords => ({
    variables: VARIABLES,
    items: itemsOf('ALLOWANCE').filter(({ code, stopped_at }) => code !== item.code && code !== 'BASIC' && !stopped_at).map(({ code }) => ({ code, ...nameOf(code) })),
    max_parts: 400,
    max_depth: 12,
  });
  const problems = (item: PayItem, parts: readonly FormulaPart[], group: string): (FormulaProblem & { items: string[] })[] => {
    const known: Vocabulary = { words: words(item), own: item.code, items: new Map(itemsOf('ALLOWANCE').map(({ code }) => [code, nameOf(code)])) };
    const found = problemsOf(parts, known).map((problem) => ({ ...problem, items: [] }));
    const circle = found.length === 0 ? circleOf(db, item.code, parts, group) : null;
    return circle ? [{ code: 'CIRCLE', at: null, items: circle }] : found;
  };
  const view = (item: PayItem, group: string): PayItemSetting => {
    const own = settingOf(db, item.code, group);
    const { calculation, formula } = effective(db, item.code, group);
    const contract = item.source === 'CONTRACT';
    const ways = item.kind === 'ADDITION' ? waysOfItem(db, item.code, group) : START_WAYS;
    const enabled = own?.enabled ?? !item.stopped_at;
    const switch_lock = lockOf(item.code, enabled);
    return {
      kind: item.kind,
      code: item.code,
      pay_group_id: group || null,
      version: own?.version ?? 0,
      enabled,
      enabled_inherited: group !== '' && own?.enabled == null,
      ...(waysInput(ways) as Required<ReturnType<typeof waysInput>> & { payment_way: PayItemSetting['payment_way']; default_payment_way: 'IN_RUN' | 'OUTSIDE_RUN' }),
      payment_way_inherited: !own?.ways,
      calculation,
      calculation_inherited: !own?.calculation,
      formula: calculation === 'FORMULA' && formula ? { parts: formula, sentence: sentence(db, item.code, formula, nameOf) } : null,
      may_switch: (group ? item.kind !== 'ALLOWANCE' : !contract) && !switch_lock,
      switch_lock,
      offered_payment_ways: item.kind === 'ADDITION' ? ['IN_RUN', 'OUTSIDE_RUN', 'BOTH'] : ['IN_RUN'],
      offered_calculations: takesFormula(item) ? ['FIXED_AMOUNT', 'FORMULA'] : builtIn(item.code) ? ['FORMULA'] : ['FIXED_AMOUNT'],
    };
  };
  const groupOf = (request: Request) => new URL(request.url).searchParams.get('pay_group_id') ?? '';
  const noFormula = (item: PayItem) => (item.kind !== 'ALLOWANCE' ? refused(409, { field: 'code', code: 'NO_FORMULA' }) : takesFormula(item) ? null : refused(409, { field: 'code', code: 'CONTRACT_ITEM' }));
  return [
    http.get('*/v1/payroll/pay-items/:kind/:code/setting', ({ params, request }) => {
      const item = find(params);
      return item ? HttpResponse.json(view(item, groupOf(request))) : refused(404);
    }),
    http.put('*/v1/payroll/pay-items/:kind/:code/setting', async ({ params, request }) => {
      const item = find(params);
      if (!item) return refused(404);
      const group = groupOf(request);
      const input = (await request.json()) as PayItemSettingInput;
      if (item.source === 'CONTRACT' && !takesFormula(item)) return refused(409, { field: 'code', code: 'CONTRACT_ITEM' });
      if (item.joined_into) return refused(409, { field: 'code', code: 'NAME_JOINED' });
      // Where the switch can be turned it is always stated; null of a pay group: as the company.
      if (group && item.kind === 'ALLOWANCE' ? input.enabled != null : group ? input.enabled === undefined : input.enabled == null)
        return refused(400, { field: 'enabled', code: group && item.kind === 'ALLOWANCE' ? 'NOT_OFFERED' : 'REQUIRED' });
      if (input.payment_way && input.payment_way !== 'IN_RUN' && item.kind !== 'ADDITION') return refused(400, { field: 'payment_way', code: 'NOT_OFFERED' });
      if (input.default_payment_way && !(input.payment_way && waysOf(input.payment_way).includes(input.default_payment_way))) return refused(400, { field: 'default_payment_way', code: 'NOT_ALLOWED' });
      const ways = input.payment_way ? { ways: waysOf(input.payment_way), default: input.default_payment_way ?? waysOf(input.payment_way)[0]! } : null;
      if (input.calculation && !view(item, group).offered_calculations.includes(input.calculation)) return refused(400, { field: 'calculation', code: 'NOT_OFFERED' });
      if (input.calculation === 'FORMULA' ? !input.formula : input.formula) return refused(400, { field: 'formula', code: input.formula ? 'NOT_ALLOWED' : 'REQUIRED' });
      if (input.formula) {
        const found = problems(item, input.formula, group);
        if (found.length > 0) return refused(400, ...found.flatMap(({ code, at, items }) => [{ field: at === null ? 'formula' : `formula.${at}`, code }, ...items.map((one) => ({ field: `circle:${one}`, code: 'CIRCLE' }))]));
      }
      const before = settingOf(db, item.code, group);
      if ((before?.version ?? 0) !== input.expected_version) return refused(409, { field: 'expected_version', code: 'STALE_VERSION' });
      if (view(item, group).switch_lock && !(input.enabled ?? !item.stopped_at)) return refused(409, { field: 'stopped', code: 'SWITCH_LOCKED' });
      // Turned off for a group: no run of it that was not sent may have an amount of the item (`item_settings::set`).
      if (group && view(item, group).enabled && !(input.enabled ?? !item.stopped_at)) {
        const held = item.open_runs.filter(({ run_id }) => db.runs.find(({ id }) => id === run_id)?.pay_group_id === group);
        if (held.length > 0) return refused(409, { field: 'stopped', code: 'IN_OPEN_RUN' }, ...held.map((run) => ({ field: `open_run:${run.run_id}`, code: run.month })));
      }
      const scopes = db.payItems.settings.get(item.code) ?? new Map<string, MockSetting>();
      scopes.set(group, { ...before, version: input.expected_version + 1, calculation: input.calculation ?? null, formula: (input.formula as FormulaPart[] | null | undefined) ?? null, ways, enabled: group ? (input.enabled ?? null) : null });
      db.payItems.settings.set(item.code, scopes);
      // How an addition is paid is for what is entered from now on.
      if (item.kind === 'ADDITION') return HttpResponse.json(view(item, group));
      for (const run of db.runs) if (run.status === 'CALCULATED' && (!group || run.pay_group_id === group)) run.needs_recalculation = true;
      return HttpResponse.json(view(item, group));
    }),
    http.get('*/v1/payroll/pay-items/:kind/:code/formula-variables', ({ params }) => {
      const item = find(params);
      return item ? (noFormula(item) ?? HttpResponse.json(words(item))) : refused(404);
    }),
    http.post('*/v1/payroll/pay-items/:kind/:code/formula-check', async ({ params, request }) => {
      const item = find(params);
      if (!item) return refused(404);
      const input = (await request.json()) as FormulaCheckInput;
      const found = problems(item, input.parts, input.pay_group_id ?? '');
      return noFormula(item) ?? HttpResponse.json({ valid: found.length === 0, problems: found.map((one) => ({ ...one, text_ar: one.code, text_en: one.code })), sentence: sentence(db, item.code, input.parts, nameOf) });
    }),
  ];
}
