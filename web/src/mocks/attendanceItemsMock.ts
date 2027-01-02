import { http, HttpResponse, type RequestHandler } from 'msw';
import { type FormulaPart, type FormulaWords, type Vocabulary, frameAround, problemsOf, sameParts } from '@/modules/payroll/formula/formulaModel';
import type { AttendanceItem, AttendanceItemCheck, AttendanceItemInput, AttendanceItemSample, PayItem } from '@/modules/payroll/payrollTypes';
import { evaluate, FULL_WAGE, OVERTIME_WORDS, VARIABLES, overtimeWays, refused, sentence } from './formulaMock';
import { printedName } from './entryNames';
import { payGroupsOf } from './payGroupsMock';
import type { PayrollDb } from './payrollHandlers';
import { type AdditionWays, START_WAYS, sameWays, waysInput, waysOf } from '@/modules/payroll/paySettings/items/additionWays';

/**
 * What attendance, leave and violations work out (T-0280 S3d, S3h, backend `attendance_items.rs`): what each is priced from and its
 * switch, for the company and each pay group. Of overtime the whole formula too (S3n). The run of the mock uses those of overtime alone.
 * Synthetic data only.
 */

interface Stated {
  version: number;
  base: FormulaPart[] | null;
  /** In place of a base: overtime alone. */
  formula?: FormulaPart[] | null;
  enabled: boolean | null;
  /** How overtime is paid; null: nothing is stated. */
  ways?: AdditionWays | null;
  /** Of the company alone. */
  description?: string | null;
}
/** By the code of the item, then by pay group ('' = the company). */
export type AttendanceItemsMock = Map<string, Map<string, Stated>>;

const CODES = ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'ABSENCE', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'MISSING_PUNCH', 'DISCIPLINARY_DEDUCTION', 'OVERTIME'];
const SETTINGS: Record<string, string> = { LATE: 'payroll.late_deduction', EARLY_LEAVE: 'payroll.early_leave_deduction', SHORT_HOURS: 'payroll.short_hours_deduction', MISSING_PUNCH: 'payroll.missing_punch_deduction' };

const samePartsOrNone = (a: FormulaPart[] | null | undefined, b: FormulaPart[] | null) => (a && b ? sameParts(a, b) : !a && !b);
const variable = (key: string): FormulaPart => ({ type: 'VARIABLE', key });
const open: FormulaPart = { type: 'OPEN' };
const close: FormulaPart = { type: 'CLOSE' };
const by: FormulaPart = { type: 'OPERATOR', name: 'DIVIDED_BY' };
const times: FormulaPart = { type: 'OPERATOR', name: 'TIMES' };
const plus: FormulaPart = { type: 'OPERATOR', name: 'PLUS' };
const minus: FormulaPart = { type: 'OPERATOR', name: 'MINUS' };
const one: FormulaPart = { type: 'NUMBER', value: '1' };
/** Built in: the full wage; of a penalty the basic salary. */
const builtIn = (code: string): FormulaPart[] => [variable(code === 'DISCIPLINARY_DEDUCTION' ? 'BASIC_SALARY' : 'FULL_PACKAGE')];
const LOCKED = ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'DISCIPLINARY_DEDUCTION', 'OVERTIME'];

/** As `item_base::whole`: the base between brackets in the frame of the item. */
function whole(code: string, base: readonly FormulaPart[]): FormulaPart[] {
  const day = [open, open, ...base, close, by, variable('DAYS_IN_MONTH'), close];
  if (code === 'ABSENCE' || code === 'MISSING_PUNCH' || code === 'UNPAID_LEAVE' || code === 'DISCIPLINARY_DEDUCTION') return [...day, times, variable('DAYS')];
  if (code === 'SICK_LEAVE_REDUCED') return [open, ...day, times, variable('VALUE'), close, times, variable('MULTIPLIER')];
  if (code === 'OVERTIME') {
    const byHour = [by, variable('DAYS_IN_MONTH'), by, variable('HOURS_IN_DAY'), close];
    return [open, open, open, ...base, close, ...byHour, plus, open, variable('RATE'), minus, one, close, times, open, variable('BASIC_SALARY'), by, variable('DAYS_IN_MONTH'), close, by, variable('HOURS_IN_DAY'), close, times, variable('HOURS')];
  }
  return [open, ...day, by, variable('HOURS_IN_DAY'), close, times, variable('HOURS')];
}

/** The line of a made-up employee: 30 days, 8 hours a day (`item_example.rs`). */
function exampleOf(code: string, parts: readonly FormulaPart[], { basic_salary, items = [], quantity }: AttendanceItemSample): AttendanceItemCheck['example'] {
  const full = basic_salary + items.reduce((sum, { amount }) => sum + amount, 0);
  const byKey: Record<string, number> = { FULL_PACKAGE: full, BASIC_SALARY: basic_salary, DAYS_IN_MONTH: 30, HOURS_IN_DAY: 8, DAYS: quantity, HOURS: quantity, VALUE: quantity, MULTIPLIER: 0.25, RATE: 1.5 };
  const { value, stop } = evaluate(parts, (part) => (part.type === 'VARIABLE' ? (byKey[part.key] ?? 0) : part.type === 'ITEM' ? (items.find((item) => item.code === part.code)?.amount ?? 0) : 0));
  if (stop) return null;
  const amount = Math.max(0, code === 'OVERTIME' ? value : Math.min(value, full));
  return { amount: Math.round(amount), limited: amount !== value, quantity, unit: ['LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'OVERTIME'].includes(code) ? 'HOURS' : 'DAYS' };
}

/** The whole formula of overtime a run of this group uses; null: a base, which the run of the mock does not use. */
export function overtimeFormula({ attendance }: PayrollDb['payItems'], group: string): FormulaPart[] | null {
  const scopes = attendance.get('OVERTIME');
  return [scopes?.get(group), scopes?.get('')].find((one) => one?.formula ?? one?.base)?.formula ?? null;
}

export function attendanceItemHandlers(db: PayrollDb, allowances: () => PayItem[]): RequestHandler[] {
  const { attendance, minutes } = db.payItems;
  const nameOf = (code: string) => {
    const item = allowances().find((one) => one.code === code);
    return { name_ar: item?.name_ar ?? code, name_en: item?.name_en ?? item?.name_ar ?? code };
  };
  const words = (): FormulaWords => ({
    variables: [FULL_WAGE, VARIABLES.find(({ key }) => key === 'BASIC_SALARY')!],
    items: allowances().filter(({ code, stopped_at }) => code !== 'BASIC' && !stopped_at).map(({ code }) => ({ code, ...nameOf(code) })),
    max_parts: 60,
    max_depth: 10,
  });
  const wholeWords = (): FormulaWords => ({ ...words(), variables: OVERTIME_WORDS, max_parts: 400, max_depth: 12 });
  const view = (code: string, group: string): AttendanceItem => {
    const company = attendance.get(code)?.get('');
    const own = attendance.get(code)?.get(group);
    const stated = own?.base || own?.formula ? own : company;
    const ownFormula = stated?.formula ?? null;
    const base = ownFormula ? [] : (stated?.base ?? builtIn(code));
    const maySwitch = !LOCKED.includes(code) && (group !== '' || code === 'ABSENCE');
    const groups = payGroupsOf(db);
    const source = groups.settings.get(group)?.attendance_source ?? groups.companySource;
    const fromSheet = code === 'EARLY_LEAVE' || code === 'SHORT_HOURS' || code === 'MISSING_PUNCH';
    const formula = ownFormula ?? whole(code, base);
    return {
      code,
      kind: code === 'OVERTIME' ? 'ADDITION' : 'DEDUCTION',
      ...printedName(code),
      description: company?.description ?? null,
      pay_group_id: group || null,
      version: own?.version ?? 0,
      base,
      base_inherited: !own?.base && !own?.formula,
      whole_formula: ownFormula !== null,
      may_write_formula: code === 'OVERTIME' && db.payItems.wholeFormula,
      enabled: own?.enabled ?? company?.enabled ?? (code in SETTINGS ? minutes.get(code) === true : true),
      enabled_inherited: own?.enabled == null,
      may_switch: maySwitch,
      may_switch_on: maySwitch,
      has_effect: source === 'CONFIRMED_SHEET' || LOCKED.includes(code) || (source === 'LIVE' && !fromSheet),
      ...(waysInput(code === 'OVERTIME' ? overtimeWays(db.payItems, group) : START_WAYS) as Required<Pick<AttendanceItem, 'payment_way' | 'default_payment_way'>>),
      payment_way_inherited: !own?.ways,
      offered_payment_ways: code === 'OVERTIME' ? ['IN_RUN', 'OUTSIDE_RUN', 'BOTH'] : ['IN_RUN'],
      setting_key: SETTINGS[code] ?? null,
      formula: { parts: formula, sentence: sentence(db, code, formula, nameOf) },
    };
  };
  const problems = (parts: readonly FormulaPart[], ofWhole: boolean) => {
    const known: Vocabulary = { words: ofWhole ? wholeWords() : words(), own: null, items: new Map(allowances().map(({ code }) => [code, nameOf(code)])) };
    return problemsOf(parts, known);
  };
  const groupOf = (request: Request) => new URL(request.url).searchParams.get('pay_group_id') ?? '';
  const isGroup = (id: string) => id === '' || payGroupsOf(db).groups.some((group) => group.id === id);
  return [
    http.get('*/v1/payroll/attendance-items', ({ request }) => {
      const group = groupOf(request);
      return isGroup(group) ? HttpResponse.json({ items: CODES.map((code) => view(code, group)), base_words: words(), formula_words: db.payItems.wholeFormula ? wholeWords() : null }) : refused(404);
    }),
    http.put('*/v1/payroll/attendance-items/:code', async ({ params, request }) => {
      const code = String(params.code);
      const group = groupOf(request);
      if (!CODES.includes(code) || !isGroup(group)) return refused(404);
      const input = (await request.json()) as AttendanceItemInput;
      const now = view(code, group);
      if (now.version !== input.expected_version) return refused(409, { field: 'expected_version', code: 'STALE_VERSION' });
      if (input.enabled != null && !now.may_switch) return refused(400, { field: 'enabled', code: 'NOT_OFFERED' });
      if (input.description != null && group) return refused(400, { field: 'description', code: 'NOT_OFFERED' });
      if (input.description && [...input.description.trim()].length > 500) return refused(400, { field: 'description', code: 'TOO_LONG' });
      if (input.payment_way && input.payment_way !== 'IN_RUN' && code !== 'OVERTIME') return refused(400, { field: 'payment_way', code: 'NOT_OFFERED' });
      if (input.default_payment_way && !(input.payment_way && waysOf(input.payment_way).includes(input.default_payment_way))) return refused(400, { field: 'default_payment_way', code: 'NOT_ALLOWED' });
      let base = (input.base as FormulaPart[] | null | undefined) ?? null;
      let formula = (input.formula as FormulaPart[] | null | undefined) ?? null;
      if (base && formula) return refused(400, { field: 'formula', code: 'NOT_ALLOWED' });
      const standing = attendance.get(code)?.get(group)?.formula;
      if (standing && input.formula === undefined) return refused(400, { field: 'formula', code: 'REQUIRED' });
      if (formula && !now.may_write_formula && !(standing && sameParts(standing, formula))) return refused(400, { field: 'formula', code: 'NOT_OFFERED' });
      const field = formula ? 'formula' : 'base';
      const written = formula ?? base;
      const found = written ? problems(written, formula !== null) : [];
      if (found.length > 0) return refused(400, ...found.map(({ code: problem, at }) => ({ field: at === null ? field : `${field}.${at}`, code: problem })));
      // The frame around a base is kept as that base.
      const around = formula && frameAround(whole(code, []), []);
      const inside = formula && around ? formula.slice(around.before.length, formula.length - around.after.length) : null;
      if (formula && inside && sameParts(whole(code, inside), formula) && problems(inside, false).length === 0) [base, formula] = [inside, null];
      const scopes = attendance.get(code) ?? new Map<string, Stated>();
      const before = scopes.get(group);
      const enabled = input.enabled ?? null;
      const description = input.description == null ? (before?.description ?? null) : input.description.trim() || null;
      const ways = input.payment_way === undefined ? (before?.ways ?? null) : input.payment_way ? { ways: waysOf(input.payment_way), default: input.default_payment_way ?? waysOf(input.payment_way)[0]! } : null;
      const same = sameWays(before?.ways ?? null, ways) && (before?.enabled ?? null) === enabled && samePartsOrNone(before?.base, base) && samePartsOrNone(before?.formula, formula);
      if (!same || description !== (before?.description ?? null)) {
        scopes.set(group, { version: now.version + 1, base, formula, enabled, description, ways });
        attendance.set(code, scopes);
        if (!same && code !== 'DISCIPLINARY_DEDUCTION') for (const run of db.runs) if (run.status === 'CALCULATED' && (!group || run.pay_group_id === group)) run.needs_recalculation = true;
      }
      return HttpResponse.json(view(code, group));
    }),
    http.post('*/v1/payroll/attendance-items/:code/base-check', async ({ params, request }) => {
      const code = String(params.code);
      if (!CODES.includes(code)) return refused(404);
      const { base, formula, sample } = (await request.json()) as { base?: FormulaPart[]; formula?: FormulaPart[]; sample?: AttendanceItemSample };
      if (formula && (code !== 'OVERTIME' || !db.payItems.wholeFormula)) return refused(400, { field: 'formula', code: 'NOT_OFFERED' });
      if (!formula && !base) return refused(400, { field: 'base', code: 'REQUIRED' });
      const found = problems(formula ?? base!, formula !== undefined);
      const most = ['LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'OVERTIME'].includes(code) ? 31 : 30;
      const unknown = sample?.items?.findIndex((item) => !words().items.some((one) => one.code === item.code)) ?? -1;
      if (unknown >= 0) return refused(400, { field: `sample.items[${unknown}].code`, code: 'INVALID_VALUE' });
      if (sample && (sample.quantity < 1 || sample.quantity > most)) return refused(400, { field: 'sample.quantity', code: 'OUT_OF_RANGE' });
      return HttpResponse.json({ example: sample && found.length === 0 ? exampleOf(code, formula ?? whole(code, base!), sample) : null, valid: found.length === 0, problems: found.map((one) => ({ ...one, items: [], text_ar: one.code, text_en: one.code })), sentence: sentence(db, code, formula ?? whole(code, base!), nameOf) });
    }),
  ];
}
