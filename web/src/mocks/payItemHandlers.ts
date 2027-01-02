import { http, HttpResponse } from 'msw';
import { allowanceKey } from '@/modules/payroll/entryName';
import { ENTRY_TYPES } from '@/modules/payroll/payrollModel';
import type { PayItem, PayItemInput, PayItemKind, PayItemPatch, RemovedPayItem, RunColumn } from '@/modules/payroll/payrollTypes';
import { type AttendanceItemsMock, attendanceItemHandlers } from './attendanceItemsMock';
import type { MockEntryName } from './companyNameHandlers';
import { type ItemSettingsMock, bumpSetting, calculationOf, formulaHandlers, usersOf } from './formulaMock';
import { listedName, matchKey, nameRefusal, printedName, takenBySystem } from './entryNames';
import { groupIdOfRun, payGroupsOf } from './payGroupsMock';
import type { PayrollDb } from './payrollHandlers';
import { paidIn } from './payrollHandlers';

/** The pay items in the payroll mock, as backend `pay_items.rs` (T-0280 S2). */

type Kept = { description: string | null; stopped_at: string | null; version: number };
type MockAllowance = Kept & { code: string; name_ar: string; name_en: string | null };
export interface PayItemsMock {
  /** The company's allowances and the ready ones it changed, by code. */
  allowances: Map<string, MockAllowance>;
  /** The ready items the company took off its list, by `KIND CODE`; their description is kept. */
  removed: Set<string>;
  /** What the company changed about a ready addition or deduction, by code. */
  ready: Map<string, Kept>;
  settings: ItemSettingsMock;
  attendance: AttendanceItemsMock;
  /** The company's switch of the minutes, which is a company setting (not read from the settings mock). */
  minutes: Map<string, boolean>;
  /** `payroll.overtime_whole_formula`; the settings mock tells it here. */
  wholeFormula: boolean;
}
export const createPayItemsMock = (): PayItemsMock => ({ allowances: new Map(), removed: new Set(), ready: new Map(), settings: new Map(), attendance: new Map(), minutes: new Map([['LATE', true]]), wholeFormula: false });

/** As the server: what a ready allowance or housing is for. */
const ABOUT: Record<string, readonly [ar: string, en: string]> = {
  TRANSPORT: ['مبلغ شهري لتنقل الموظف بين السكن والعمل', 'A monthly amount for the way between home and work'],
  COMMISSION_ALLOWANCE: ['عمولة ثابتة تُصرف كل شهر. العمولة التي تتغير من شهر لآخر تُدخل في المسير', 'A fixed commission paid every month. One that changes from month to month is entered in the run'],
  PAY_READY_REMOTE_WORK: ['مبلغ شهري لتكاليف العمل من خارج مقر العمل', 'A monthly amount for the costs of working away from the workplace'],
  PAY_READY_MOBILE: ['مبلغ شهري للمكالمات والإنترنت لأغراض العمل', 'A monthly amount for calls and data used for work'],
  PAY_READY_FOOD: ['مبلغ شهري للوجبات', 'A monthly amount for meals'],
  PAY_READY_EDUCATION: ['مبلغ شهري لتعليم الموظف أو أبنائه', 'A monthly amount for the education of the employee or the children'],
  PAY_READY_COST_OF_LIVING: ['مبلغ شهري لمواجهة ارتفاع تكاليف المعيشة', 'A monthly amount for higher living costs'],
  HOUSING: ['بدل السكن المنصوص عليه في عقد الموظف، ومبلغه من العقد', "The housing allowance of the employee's contract; the amount comes from the contract"],
  OTHER: ['مجموع البدلات الأخرى المكتوبة في عقد الموظف بلا بند خاص بكل منها، ومبلغه من العقد', "All other allowances written in the employee's contract without an item of their own; the amount comes from the contract"],
};
/** As `entry_names::about_type`. */
const ABOUT_TYPE: Record<string, readonly [ar: string, en: string]> = {
  BONUS: ['مبلغ يُصرف مرة واحدة تقديرًا للموظف', 'A single amount to thank the employee'],
  COMMISSION: ['عمولة تتغير من شهر لآخر بحسب ما أنجزه الموظف', 'A commission that changes from month to month with what the employee achieved'],
  ADD_READY_SPECIAL_ALLOWANCE: ['مبلغ لظرف أو تكليف خاص في هذا الشهر', 'An amount for a special circumstance or task of this month'],
  ADD_READY_SALES_INCENTIVE: ['مبلغ عند بلوغ هدف المبيعات أو تجاوزه', 'An amount for reaching or passing a sales target'],
  ADD_READY_PERFORMANCE: ['مكافأة بعد تقييم أداء الموظف', "A bonus after the employee's performance review"],
  ADD_READY_KPI: ['مكافأة مرتبطة بنتائج مؤشرات محددة مسبقًا', 'A bonus tied to results of indicators agreed beforehand'],
  ADD_READY_RETENTION: ['مكافأة لمن يبقى في العمل حتى تاريخ متفق عليه', 'A bonus for staying in the job until an agreed date'],
  ADD_READY_RAMADAN: ['مكافأة بمناسبة شهر رمضان', 'A bonus for the month of Ramadan'],
  ADD_READY_EID: ['مكافأة بمناسبة العيد', 'A bonus for Eid'],
  ADD_READY_TRIP_EXPENSES: ['تعويض ما صرفه الموظف في رحلة عمل', 'Money back for what the employee spent on a business trip'],
  ADD_READY_BUSINESS_TRIP: ['ما يستحقه الموظف عن رحلة عمل كلفه بها صاحب العمل', 'What the employee is due for a business trip he was sent on'],
  ADD_READY_EXPENSE_CLAIM: ['مبلغ دفعه الموظف عن العمل ويُعاد إليه', 'Money the employee paid for work and gets back'],
  ALLOWANCE_DIFFERENCE: ['فرق في بدل لم يُصرف كاملًا', 'The missing part of an allowance that was not paid in full'],
  PRIOR_UNDERPAYMENT: ['مبلغ مستحق للموظف من شهر سابق ولم يُصرف فيه', 'An amount the employee was due in an earlier month and did not get'],
  DED_READY_PENALTY: ['خصم عن مخالفة غير مسجّلة في المخالفات، فالمسجّلة يخصمها المسير تلقائيًا', 'A deduction for a violation that was not recorded: the run takes a recorded one by itself'],
  DED_READY_ADJUSTMENT: ['خصم لمرة واحدة يصحح مبلغًا في راتب هذا الشهر', 'A single deduction that corrects an amount in the pay of this month'],
  ADVANCE_RECOVERY: ['استرداد سلفة على الراتب صُرفت للموظف ولم تُسجَّل في السلف', 'Takes back a salary advance that was paid to the employee and not recorded as a loan'],
  DAMAGE_OR_LOSS: ['قيمة ضرر أو فقد تسبب به الموظف في ممتلكات الشركة', 'The value of company property the employee damaged or lost'],
  TRAFFIC_FINE: ['مخالفة مرورية على مركبة الشركة يتحملها الموظف', 'A traffic fine on a company vehicle that the employee bears'],
  PHONE_BILL: ['ما زاد من فاتورة هاتف العمل ويتحمله الموظف', 'The part of the work phone bill that the employee bears'],
  PRIOR_OVERPAYMENT: ['استرداد مبلغ صُرف للموظف بالزيادة في شهر سابق', 'Takes back an amount the employee was paid too much in an earlier month'],
  OTHER_DEDUCTION: ['خصم لا تناسبه الأنواع الأخرى، وتُكتب معه ملاحظة توضحه', 'A deduction that fits no other type; a note says what it is'],
  OTHER_ADDITION: ['إضافة لا تناسبها الأنواع الأخرى، وتُكتب معها ملاحظة توضحها', 'An addition that fits no other type; a note says what it is'],
};
const aboutOf = (code: string) => (ABOUT[code] ? { ready_description_ar: ABOUT[code][0], ready_description_en: ABOUT[code][1] } : {});

/** As `components::READY_ALLOWANCES`. `older`: names it had before. `off`: off until the company switches it on. `own`: codes a company gave the same allowance itself, before it was ready. */
const READY_ALLOWANCES: Record<string, { name_ar: string; name_en: string; fixed?: true; off?: true; older?: readonly string[]; own?: readonly string[] }> = {
  TRANSPORT: { name_ar: 'بدل مواصلات', name_en: 'Transportation', fixed: true, older: ['بدل النقل'] },
  COMMISSION_ALLOWANCE: { name_ar: 'عمولة', name_en: 'Commission', fixed: true, off: true },
  PAY_READY_REMOTE_WORK: { name_ar: 'بدل العمل عن بعد', name_en: 'Remote work allowance', own: ['REMOTE_WORK'] },
  PAY_READY_MOBILE: { name_ar: 'بدل هاتف', name_en: 'Mobile allowance', own: ['PHONE', 'MOBILE'] },
  PAY_READY_FOOD: { name_ar: 'بدل الطعام', name_en: 'Food allowance', own: ['FOOD'] },
  PAY_READY_EDUCATION: { name_ar: 'بدل تعليم', name_en: 'Education allowance', own: ['EDUCATION', 'EDUCATIONAL'] },
  PAY_READY_COST_OF_LIVING: { name_ar: 'بدل غلاء المعيشة', name_en: 'Cost of living allowance', own: ['COST_OF_LIVING'] },
};
/** The items of the first card, in its order. */
const FIRST_ITEMS = ['BASIC', 'TRANSPORT', 'HOUSING', 'COMMISSION_ALLOWANCE'];
const SINCE_THE_START = '2026-01-01T00:00:00Z';
/** One of ours that nobody touched yet. */
const untouched = (code: string): MockAllowance => ({ ...NEW, code, name_ar: READY_ALLOWANCES[code]!.name_ar, name_en: READY_ALLOWANCES[code]!.name_en, stopped_at: READY_ALLOWANCES[code]!.off ? SINCE_THE_START : null });
const isCalled = ({ name_ar, older = [] }: (typeof READY_ALLOWANCES)[string], name: string) => [name_ar, ...older].some((one) => allowanceKey(one) === allowanceKey(name));
/** The company has the same allowance as an item of its own, by name or by code: then it is not offered the ready one. */
const isOwnItem = (ready: (typeof READY_ALLOWANCES)[string], item: Pick<MockAllowance, 'code' | 'name_ar'>) =>
  isCalled(ready, item.name_ar) || (ready.own ?? []).includes(item.code.replace(/_ALLOWANCE$/, ''));
const NEW: Kept = { description: null, stopped_at: null, version: 0 };
type Detail = { field: string; code: string };

function refused(status: 400 | 404 | 409, ...details: Detail[]) {
  const code = { 400: 'VALIDATION_FAILED', 404: 'NOT_FOUND', 409: 'CONFLICT' }[status];
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}
const clean = (text: string | null | undefined) => (text ?? '').trim().replace(/\s+/g, ' ');
/** As `open_use`: a trial run counts for the entries in it, not for the allowances it would pay. */
const openRuns = (db: PayrollDb, trials: boolean) => db.runs.filter((run) => (run.status === 'DRAFT' || run.status === 'CALCULATED') && (trials || !run.is_trial)).sort((a, b) => a.month.localeCompare(b.month));

/** Every allowance somebody has is in the list, as the database makes the item for it. */
function storedAllowances(db: PayrollDb): Map<string, MockAllowance> {
  for (const { code, name_ar, name_en } of db.components) {
    if (!db.payItems.allowances.has(code)) db.payItems.allowances.set(code, { ...NEW, version: 1, code, name_ar, name_en: name_en === name_ar ? null : name_en });
  }
  return db.payItems.allowances;
}

export const allowanceStopped = (db: PayrollDb, code: string) => Boolean((db.payItems.allowances.get(code) ?? (READY_ALLOWANCES[code] ? untouched(code) : null))?.stopped_at);
export const readyStopped = (db: PayrollDb, code: string) => Boolean(db.payItems.ready.get(code)?.stopped_at);
/** A ready type of S3f or S3l whose name an item of the company already has: the company keeps its own (`entry_names::own_instead`). */
export const hasOwnInstead = (db: PayrollDb, code: string) => /^(ADD|DED)_READY_/.test(code) && db.entryNames.some((name) => listedName(name.kind, name.name_ar)?.code === code);
export const hasAllowanceCode = (db: PayrollDb, code: string) => storedAllowances(db).has(code) || code in READY_ALLOWANCES;
/** The allowance the company calls so, before or after somebody has it; else the ready one of that name, today's or an older one. */
export function allowanceNamed(db: PayrollDb, name: string): MockAllowance | undefined {
  const stored = storedAllowances(db);
  const ready = Object.keys(READY_ALLOWANCES).find((code) => isCalled(READY_ALLOWANCES[code]!, name));
  return [...stored.values()].find((one) => allowanceKey(one.name_ar) === allowanceKey(name)) ?? (ready ? (stored.get(ready) ?? untouched(ready)) : undefined);
}

const blank = { calculation: 'FIXED_AMOUNT', use_count: 0, employee_count: null, last_month: null, open_runs: [], joined_into: null, legal_basis: null, legal_basis_note: null } as const;

/** Ready items that no page fills yet: their switch is locked while it is on (`pay_items::NOT_FILLED`). */
const NOT_FILLED = ['ADD_READY_EXPENSE_CLAIM', 'ADD_READY_BUSINESS_TRIP'];
/** Ready items that stay on the list. */
const KEPT_READY = ['TRANSPORT', 'COMMISSION_ALLOWANCE'];
const takenOff = (db: PayrollDb, kind: PayItemKind, code: string) => db.payItems.removed.has(`${kind} ${code}`);
/** Everybody whose contract has housing. */
const withHousing = (db: PayrollDb) => [...db.people.contracts.values()].filter((contracts) => (contracts.at(-1)?.housing_allowance ?? 0) > 0).length;

/** What the company can describe of the contract; the description and the version stand on the setting. */
const DESCRIBED = ['HOUSING', 'OTHER'];
function contractKept(db: PayrollDb, code: string) {
  const setting = db.payItems.settings.get(code)?.get('');
  return { description: setting?.description ?? null, stopped_at: setting?.stopped_at ?? null, version: setting?.version ?? 0 };
}

function ofRun(db: PayrollDb, run: PayrollDb['runs'][number]) {
  const id = groupIdOfRun(db, run);
  const group = payGroupsOf(db).groups.find((one) => one.id === id)!;
  return { run_id: run.id, month: run.month, status: run.status, pay_group_id: id, pay_group_name_ar: group.name_ar, pay_group_name_en: group.name_en ?? null };
}

/** How the item stands for the pay group, as `PayItemGroupSetting`. */
function inGroup(db: PayrollDb, item: PayItem, group: string): PayItem {
  const own = db.payItems.settings.get(item.code)?.get(group);
  return { ...item, pay_group_setting: { enabled: own?.enabled ?? !item.stopped_at, enabled_inherited: own?.enabled == null, version: own?.version ?? 0 } };
}

function allowances(db: PayrollDb): PayItem[] {
  const stored = storedAllowances(db);
  const view = (item: MockAllowance, source: 'READY' | 'COMPANY'): PayItem => {
    const rows = db.components.filter(({ code }) => code === item.code);
    return {
      ...blank,
      ...item,
      ...aboutOf(item.code),
      kind: 'ALLOWANCE',
      calculation: calculationOf(db, item.code),
      source,
      section: READY_ALLOWANCES[item.code]?.fixed ? 'FIXED' : 'REMAINING',
      use_count: rows.length,
      employee_count: new Set(rows.filter(({ effective_to }) => !effective_to || effective_to >= db.today).map(({ employee_id }) => employee_id)).size,
      open_runs: openRuns(db, false).flatMap((run) => {
        const paid = new Set(paidIn(db, run).map(({ id }) => id));
        const people = new Set(rows.filter((row) => paid.has(row.employee_id) && row.effective_from <= run.period_end && (!row.effective_to || row.effective_to >= run.period_end)).map(({ employee_id }) => employee_id));
        return people.size > 0 ? [{ ...ofRun(db, run), employee_count: people.size }] : [];
      }),
    };
  };
  const contract = (['BASIC', 'HOUSING', 'OTHER'] as const).map(
    (code): PayItem => ({ ...blank, ...NEW, ...(DESCRIBED.includes(code) ? contractKept(db, code) : {}), ...aboutOf(code), ...printedName(code), kind: 'ALLOWANCE', code, calculation: calculationOf(db, code), source: 'CONTRACT', section: code === 'OTHER' ? 'REMAINING' : 'FIXED', open_runs: [] }),
  );
  const own = [...stored.values()].filter(({ code }) => !(code in READY_ALLOWANCES)).sort((a, b) => a.name_ar.localeCompare(b.name_ar, 'ar'));
  const ready = Object.entries(READY_ALLOWANCES).flatMap(([code, names]) => {
    const kept = stored.get(code);
    if (!kept && own.some((one) => isOwnItem(names, one))) return [];
    return [view(kept ?? untouched(code), 'READY')];
  });
  const place = ({ code }: PayItem) => (FIRST_ITEMS.includes(code) ? FIRST_ITEMS.indexOf(code) : FIRST_ITEMS.length);
  return [...contract, ...ready, ...own.map((one) => view(one, 'COMPANY'))].sort((a, b) => place(a) - place(b));
}

function variable(db: PayrollDb, kind: 'ADDITION' | 'DEDUCTION'): PayItem[] {
  const use = (code: string) => {
    const entries = db.entries.filter((entry) => entry.kind === kind && entry.code === code);
    const inRun = (id: string) => entries.filter((entry) => entry.run_id === id);
    return {
      use_count: entries.length,
      last_month: db.runs.filter((run) => inRun(run.id).length > 0).map(({ month }) => month).sort().at(-1) ?? null,
      open_runs: openRuns(db, true).flatMap((run) => (inRun(run.id).length > 0 ? [{ ...ofRun(db, run), employee_count: new Set(inRun(run.id).map(({ employee_id }) => employee_id)).size }] : [])),
    };
  };
  return [
    ...ENTRY_TYPES[kind].filter((code) => !hasOwnInstead(db, code)).map((code): PayItem => ({ ...blank, ...NEW, ...(ABOUT_TYPE[code] ? { ready_description_ar: ABOUT_TYPE[code][0], ready_description_en: ABOUT_TYPE[code][1] } : {}), ...takenBySystem(kind, code), ...db.payItems.ready.get(code), ...printedName(code), ...use(code), kind, code, source: 'READY', section: 'VARIABLE' })),
    ...db.entryNames
      .filter((name) => name.kind === kind)
      .sort((a, b) => a.name_ar.localeCompare(b.name_ar, 'ar'))
      .map(
        (name): PayItem => ({
          ...blank,
          ...use(name.code),
          kind,
          code: name.code,
          source: 'COMPANY',
          section: 'VARIABLE',
          name_ar: name.name_ar,
          name_en: name.name_en ?? null,
          description: name.description ?? null,
          stopped_at: name.stopped_at ?? null,
          version: name.version ?? 1,
          joined_into: name.joined_into ?? null,
          legal_basis: name.legal_basis ?? null,
          legal_basis_note: name.legal_basis_note ?? null,
          ...takenBySystem(kind, name.code, name.name_ar, name.name_en),
        }),
      ),
  ];
}

/** `payroll::columns::items_nobody_has`: every item in use that is not a column of the run yet, each code and kind once. */
export function itemsNobodyHas(db: PayrollDb, columns: ReadonlyArray<Pick<RunColumn, 'code' | 'kind'>>, outside: ReadonlyArray<{ code: string }>): RunColumn[] {
  const known = new Set([...columns.map(({ kind, code }) => `${kind}:${code}`), ...outside.map(({ code }) => `EARNING:${code}`)]);
  return (['ALLOWANCE', 'ADDITION', 'DEDUCTION'] as const).flatMap((kind) =>
    itemsOf(db, kind).flatMap(({ code, name_ar, name_en, stopped_at, joined_into }): RunColumn[] => {
      const line = kind === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING';
      if (stopped_at || joined_into || known.has(`${line}:${code}`)) return [];
      known.add(`${line}:${code}`);
      return [{ code, kind: line, name_ar, name_en: name_en ?? name_ar, amount: 0, employee_count: 0, group: kind === 'ALLOWANCE' ? 'FIXED_PAY' : kind }];
    }),
  );
}

const listOf = (db: PayrollDb, kind: PayItemKind): PayItem[] => (kind === 'ALLOWANCE' ? allowances(db) : variable(db, kind)).map((item) => ({ ...item, switch_lock: NOT_FILLED.includes(item.code) && !item.stopped_at ? 'NOT_FILLED' : null }));
const itemsOf = (db: PayrollDb, kind: PayItemKind) => listOf(db, kind).filter(({ code }) => !takenOff(db, kind, code));
const removedOf = (db: PayrollDb, kind: PayItemKind): RemovedPayItem[] =>
  listOf(db, kind)
    .filter(({ code }) => takenOff(db, kind, code))
    .map(({ code, name_ar, name_en, ready_description_ar, ready_description_en }) => ({ kind, code, name_ar, name_en, description_ar: ready_description_ar ?? null, description_en: ready_description_en ?? null }));

/** What is wrong with the names, by the rules of the kind. `own` = the code of the item that is renamed. */
function nameProblem(db: PayrollDb, kind: PayItemKind, name_ar: string, name_en: string, own: string | null) {
  const removed = removedOf(db, kind).find((item) => matchKey(item.name_ar) === matchKey(name_ar));
  if (removed) return refused(409, { field: 'name_ar', code: 'LISTED_NAME' }, { field: 'removed_item', code: removed.code });
  if (kind !== 'ALLOWANCE' && listedName(kind, name_ar)) return refused(409, { field: 'name_ar', code: 'LISTED_NAME' });
  const most = kind === 'ALLOWANCE' ? 100 : 60;
  const problems = (['name_ar', 'name_en'] as const).flatMap((field): Detail[] => {
    const name = field === 'name_ar' ? name_ar : name_en;
    if (!name) return field === 'name_ar' ? [{ field, code: 'REQUIRED' }] : [];
    if ([...name].length > most) return [{ field, code: 'TOO_LONG' }];
    return nameRefusal.name(field, name, kind).filter(({ code }) => code !== 'TOO_LONG');
  });
  if (problems.length > 0) return refused(400, ...problems);
  const key = kind === 'ALLOWANCE' ? allowanceKey : matchKey;
  const others = itemsOf(db, kind).filter((item) => item.code !== own && (kind === 'ALLOWANCE' || item.source === 'COMPANY'));
  const older = (item: PayItem) => kind === 'ALLOWANCE' && item.code in READY_ALLOWANCES && isCalled(READY_ALLOWANCES[item.code]!, name_ar);
  return others.some((item) => key(item.name_ar) === key(name_ar) || older(item)) ? refused(409, { field: 'name_ar', code: 'NAME_TAKEN' }) : null;
}

/** The item as it stands, or why it cannot be changed. */
function held(db: PayrollDb, kind: PayItemKind, code: string, version: number, describes = false): PayItem | Response {
  const item = itemsOf(db, kind).find((one) => one.code === code);
  if (!item) return refused(404);
  if (item.source === 'CONTRACT' && !(describes && DESCRIBED.includes(code))) return refused(409, { field: 'code', code: 'CONTRACT_ITEM' });
  if (item.joined_into) return refused(409, { field: 'code', code: 'NAME_JOINED' });
  return item.version === version ? item : refused(409, { field: 'expected_version', code: 'STALE_VERSION' });
}

export function payItemHandlers(db: PayrollDb) {
  const params = (raw: Record<string, unknown>) => ({ kind: String(raw.kind) as PayItemKind, code: String(raw.code) });
  return [
    ...formulaHandlers(db, (kind) => itemsOf(db, kind)),
    ...attendanceItemHandlers(db, () => itemsOf(db, 'ALLOWANCE')),
    http.get('*/v1/payroll/pay-items', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const [kind, group] = [query.get('kind') as PayItemKind | null, query.get('pay_group_id')];
      if (group && !payGroupsOf(db).groups.some(({ id }) => id === group)) return refused(404);
      const items = (['ALLOWANCE', 'ADDITION', 'DEDUCTION'] as const).filter((one) => !kind || one === kind).flatMap((one) => itemsOf(db, one));
      const removed_items = (['ALLOWANCE', 'ADDITION', 'DEDUCTION'] as const).filter((one) => !kind || one === kind).flatMap((one) => removedOf(db, one));
      return HttpResponse.json({ removed_items, items: group ? items.map((item) => inGroup(db, item, group)) : items, may_change: true });
    }),
    http.post('*/v1/payroll/pay-items', async ({ request }) => {
      const input = (await request.json()) as PayItemInput;
      const { kind } = input;
      const description = input.description?.trim() || null;
      const note = input.legal_basis_note?.trim() || null;
      if (description && [...description].length > 500) return refused(400, { field: 'description', code: 'TOO_LONG' });
      if (note && [...note].length > 500) return refused(400, { field: 'legal_basis_note', code: 'TOO_LONG' });
      if (kind === 'DEDUCTION' ? !input.legal_basis : input.legal_basis || note) return refused(400, { field: 'legal_basis', code: kind === 'DEDUCTION' ? 'REQUIRED' : 'NOT_ALLOWED' });
      const [name_ar, name_en] = [clean(input.name_ar), clean(input.name_en)];
      const problem = nameProblem(db, kind, name_ar, name_en, null);
      if (problem) return problem;
      const code = `${kind === 'ALLOWANCE' ? 'PAY' : 'NAME'}_MOCK${++db.seq}`;
      const names = { code, name_ar, name_en: name_en || null, description, version: 1 };
      if (kind === 'ALLOWANCE') db.payItems.allowances.set(code, { ...names, stopped_at: null });
      else db.entryNames.push({ ...names, kind, listed: false, legal_basis: input.legal_basis ?? null, legal_basis_note: note });
      return HttpResponse.json(itemsOf(db, kind).find((item) => item.code === code), { status: 201 });
    }),
    http.patch('*/v1/payroll/pay-items/:kind/:code', async ({ params: raw, request }) => {
      const { kind, code } = params(raw);
      const patch = (await request.json()) as PayItemPatch;
      // Of housing and the other allowances only the description is changed here; the rest is the contract's.
      const describes = patch.name_ar == null && patch.name_en == null && (patch.stopped !== true || code === 'HOUSING') && patch.legal_basis == null && patch.legal_basis_note == null;
      const before = held(db, kind, code, patch.expected_version, describes);
      if (before instanceof Response) return before;
      const description = patch.description == null ? before.description : patch.description.trim() || null;
      if (description && [...description].length > 500) return refused(400, { field: 'description', code: 'TOO_LONG' });
      if (before.source === 'CONTRACT') {
        const off = patch.stopped ?? before.stopped_at !== null;
        const people = off && !before.stopped_at ? withHousing(db) : 0;
        if (people > 0) return refused(409, { field: 'stopped', code: 'IN_CONTRACTS' }, { field: 'employee_count', code: String(people) });
        if (description !== before.description || off !== (before.stopped_at !== null)) bumpSetting(db, code, { description, stopped_at: off ? (before.stopped_at ?? new Date().toISOString()) : null });
        return HttpResponse.json(itemsOf(db, kind).find((item) => item.code === code));
      }
      const stopped = patch.stopped ?? before.stopped_at !== null;
      if (stopped && !before.stopped_at && before.switch_lock) return refused(409, { field: 'stopped', code: 'SWITCH_LOCKED' });
      if (stopped && !before.stopped_at && before.open_runs.length > 0) {
        return refused(409, { field: 'stopped', code: 'IN_OPEN_RUN' }, ...before.open_runs.map((run) => ({ field: `open_run:${run.run_id}`, code: run.month })));
      }
      const users = stopped && !before.stopped_at ? usersOf(db, code) : [];
      if (users.length > 0) return refused(409, { field: 'stopped', code: 'IN_FORMULA' }, ...users);
      const renames = patch.name_ar != null || patch.name_en != null;
      const readyType = before.source === 'READY' && kind !== 'ALLOWANCE';
      // The name an allowance has may be sent along.
      const newName = (['name_ar', 'name_en'] as const).find((field) => patch[field] != null && clean(patch[field]) !== (before[field] ?? ''));
      if (before.source === 'READY' && kind === 'ALLOWANCE' && newName) return refused(400, { field: newName, code: 'NOT_ALLOWED' });
      if (readyType && renames) return refused(400, { field: 'name_ar', code: 'NOT_ALLOWED' });
      if ((readyType || kind !== 'DEDUCTION') && (patch.legal_basis != null || patch.legal_basis_note != null)) return refused(400, { field: 'legal_basis', code: 'NOT_ALLOWED' });
      const name_ar = clean(patch.name_ar ?? before.name_ar);
      const name_en = clean(patch.name_en ?? before.name_en) || null;
      if (renames) {
        const problem = nameProblem(db, kind, name_ar, name_en ?? '', code);
        if (problem) return problem;
      }
      const legal_basis = patch.legal_basis ?? before.legal_basis;
      const legal_basis_note = (patch.legal_basis_note ?? before.legal_basis_note)?.trim() || null;
      if (!legal_basis && legal_basis_note) return refused(400, { field: 'legal_basis', code: 'REQUIRED' });
      if (legal_basis_note && [...legal_basis_note].length > 500) return refused(400, { field: 'legal_basis_note', code: 'TOO_LONG' });
      const renamed = name_ar !== before.name_ar || name_en !== before.name_en;
      const same = !renamed && description === before.description && stopped === (before.stopped_at !== null) && legal_basis === before.legal_basis && legal_basis_note === before.legal_basis_note;
      if (same) return HttpResponse.json(before);
      const kept: Kept = { description, stopped_at: stopped ? (before.stopped_at ?? new Date().toISOString()) : null, version: before.version + 1 };
      if (stopped !== (before.stopped_at !== null)) bumpSetting(db, code);
      if (kind === 'ALLOWANCE') {
        db.payItems.allowances.set(code, { ...kept, code, name_ar, name_en });
        for (const row of db.components.filter((one) => one.code === code)) Object.assign(row, { name_ar, name_en: name_en ?? name_ar });
      } else if (readyType) db.payItems.ready.set(code, kept);
      else {
        Object.assign(db.entryNames.find((name) => name.code === code) as MockEntryName, { ...kept, name_ar, name_en, legal_basis, legal_basis_note });
        for (const entry of db.entries.filter((one) => one.code === code && before.open_runs.some((run) => run.run_id === one.run_id))) Object.assign(entry, { name_ar, name_en: name_en ?? undefined });
      }
      if (renamed) for (const run of db.runs) if (run.status === 'CALCULATED' && before.open_runs.some(({ run_id }) => run_id === run.id)) run.needs_recalculation = true;
      return HttpResponse.json(itemsOf(db, kind).find((item) => item.code === code));
    }),
    http.delete('*/v1/payroll/pay-items/:kind/:code', ({ params: raw, request }) => {
      const { kind, code } = params(raw);
      const item = held(db, kind, code, Number(new URL(request.url).searchParams.get('expected_version')));
      if (item instanceof Response) return item;
      if (KEPT_READY.includes(code)) return refused(409, { field: 'code', code: 'READY_ITEM' });
      if (item.switch_lock) return refused(409, { field: 'code', code: 'SWITCH_LOCKED' });
      const onPayslip = kind === 'ALLOWANCE' && [...db.payslips.values()].some((slips) => slips.some((slip) => slip.lines.some((line) => line.code === code)));
      const joinedHere = db.entryNames.some((name) => name.joined_into === code);
      if (item.use_count > 0 || onPayslip || joinedHere) {
        const entries = db.entries.filter((entry) => entry.kind === kind && entry.code === code);
        const people = new Set((kind === 'ALLOWANCE' ? db.components.filter((row) => row.code === code) : entries).map(({ employee_id }) => employee_id)).size;
        const runs = new Set(entries.map(({ run_id }) => run_id)).size;
        return refused(
          409,
          { field: 'code', code: 'ITEM_USED' },
          ...(people > 0 ? [{ field: 'employee_count', code: String(people) }] : []),
          ...(runs > 0 ? [{ field: 'run_count', code: String(runs) }] : []),
          ...(item.stopped_at ? [] : [{ field: 'instead', code: 'SWITCH_OFF' }]),
        );
      }
      const users = usersOf(db, code);
      if (users.length > 0) return refused(409, { field: 'code', code: 'IN_FORMULA' }, ...users);
      if (item.source === 'READY') db.payItems.removed.add(`${kind} ${code}`);
      else if (kind === 'ALLOWANCE') db.payItems.allowances.delete(code);
      else db.entryNames.splice(db.entryNames.findIndex((name) => name.code === code), 1);
      return new HttpResponse(null, { status: 204 });
    }),
    http.post('*/v1/payroll/pay-items/:kind/:code/restore', ({ params: raw }) => {
      const { kind, code } = params(raw);
      if (!db.payItems.removed.delete(`${kind} ${code}`)) return refused(404);
      const item = itemsOf(db, kind).find((one) => one.code === code)!;
      const kept: Kept = { description: item.description, stopped_at: null, version: item.version + 1 };
      if (kind === 'ALLOWANCE') db.payItems.allowances.set(code, { ...kept, code, name_ar: item.name_ar, name_en: item.name_en });
      else db.payItems.ready.set(code, kept);
      return HttpResponse.json(itemsOf(db, kind).find((one) => one.code === code));
    }),
  ];
}
