import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Schemas } from '@datropix/api-client';
import { type FormulaKind, type FormulaSample, type FormulaVersion, type GroupFormulas, type GroupLeavePay, type GroupLeavePayInput, type SettlementFormulaBase, type SettlementFormulaInput, type SettlementFormulaPreview, type SettlementFormulaPreviewInput, type SettlementSettingName, type SettlementSettings, type SettlementSettingsInput, allowancesOf, versionOn, versionsOf } from '@/modules/eos/settings/settingsModel';
import { type FormulaPart, problemsOf } from '@/modules/payroll/formula/formulaModel';
import { FULL_WAGE, STOPPED, evaluate, refused, sentence, variable } from './formulaMock';

/**
 * The settings of settlements and the formulas of the pay groups, as `backend/crates/eos/src/settlement_settings.rs` and
 * `settlement_formulas.rs`: the same refusals on the same fields, with fewer fixed cases. Synthetic data only.
 */

type Group = Pick<Schemas['PayGroup'], 'id' | 'legal_entity_id' | 'name_ar' | 'name_en' | 'is_default' | 'active'>;
type Allowance = Schemas['LeavePayAllowance'];

export interface SettlementSettingsDb {
  groups: () => readonly Group[];
  settings: Pick<SettlementSettings, 'final_needs_sheet' | 'leave_needs_sheet' | 'advance_min_days' | 'version'>;
  notInEffect: SettlementSettingName[];
  /** By pay group; none: the full wage. */
  leavePay: Map<string, { basis: GroupLeavePay['basis']; codes: string[]; version: number }>;
  /** Every allowance of the company that is in use or that somebody has. */
  allowances: Allowance[];
  /** Those of them that are switched off: a formula that names one stays, a new version cannot. */
  off: string[];
  versions: Map<string, FormulaVersion[]>;
  /** What the rules of the company give above the law: days of a month of leave, and the share of the first years. */
  rules: { leaveDays: number; firstRate: string };
  /** The caller holds `eos.rule.manage`. */
  mayChange: boolean;
  /** The caller holds `eos.settlement.read`. */
  mayRead: boolean;
  today: string;
  seq: number;
}

export function createSettlementSettingsDb(given: Partial<SettlementSettingsDb> & Pick<SettlementSettingsDb, 'groups'>): SettlementSettingsDb {
  return {
    settings: { final_needs_sheet: false, leave_needs_sheet: false, advance_min_days: null, version: 0 },
    notInEffect: ['LEAVE_NEEDS_SHEET', 'ADVANCE_MIN_DAYS', 'LEAVE_PAY_BASIS'],
    leavePay: new Map(),
    allowances: [
      { code: 'HOUSING', name_ar: 'بدل السكن', name_en: 'Housing allowance', held: true },
      { code: 'TRANSPORT', name_ar: 'بدل النقل', name_en: 'Transport allowance', held: true },
    ],
    off: [],
    versions: new Map(),
    rules: { leaveDays: 30, firstRate: '0.5' },
    mayChange: true,
    mayRead: true,
    today: new Date().toISOString().slice(0, 10),
    seq: 0,
    ...given,
  };
}

const WORDS = [
  { ...variable('AWARD_WAGE', 'الأجر الشهري للمكافأة', 'Monthly wage of the award'), description_ar: 'أجره الشهري في آخر يوم عمل كما تحدده قواعد نهاية الخدمة للمكافأة، ومعه كل بدلاته الثابتة. تحسب عليه المكافأة وحدها.', description_en: 'His monthly wage on the last working day, as the end-of-service rules set it for the award, with all his recurring allowances. Only the award is counted on it.' },
  { ...variable('LEAVE_WAGE', 'الأجر الشهري لرصيد الإجازات', 'Monthly wage of the leave balance'), description_ar: 'أجره الشهري في آخر يوم عمل كما تحدده قواعد نهاية الخدمة لرصيد الإجازات، ومعه كل بدلاته الثابتة. يُصرف به رصيد الإجازات وحده.', description_en: 'His monthly wage on the last working day, as the end-of-service rules set it for the leave balance, with all his recurring allowances. Only the leave balance is paid at it.' },
  { ...FULL_WAGE, description_ar: 'أجره الشهري الكامل في آخر يوم عمل: الأساسي والسكن وكل بدلاته الثابتة. يُحسب عليه هذا التعويض ومبلغ الإشعار.', description_en: 'His full monthly wage on the last working day: basic salary, housing and all his recurring allowances. This compensation and the notice money are counted on it.' },
  variable('BASIC_SALARY', 'الراتب الأساسي', 'Basic salary'),
  { ...variable('SERVICE_YEARS', 'سنوات الخدمة', 'Years of service'), description_ar: 'أيام الخدمة مقسومة على أيام سنة الخدمة في القواعد، بكسورها: 3.5 تعني ثلاث سنوات ونصف.', description_en: 'The days of service divided by the days of a service year in the rules, fractions included: 3.5 is three years and a half.' },
  { ...variable('SERVICE_DAYS', 'أيام الخدمة', 'Days of service'), description_ar: 'من تاريخ التعيين إلى آخر يوم عمل، واليومان محسوبان.', description_en: 'From the hire date to the last working day, both counted.' },
  { ...variable('LEAVE_DAYS', 'أيام الإجازة المتبقية', 'Unused leave days'), description_ar: 'ما بقي من رصيد إجازته السنوية في آخر يوم عمل، بكسوره.', description_en: 'What remains of his annual leave on the last working day, fractions included.' },
  { ...variable('FIXED_TERM_CONTRACT', 'عقد محدد المدة', 'Fixed-term contract'), description_ar: 'شرط: صحيح إذا كان للعقد مدة محددة، وخطأ إذا كان غير محدد المدة. يُستخدم داخل «إذا».', description_en: 'A condition: TRUE when the contract has an end, FALSE when it has none. Used inside IF.' },
  { ...variable('REMAINING_CONTRACT_DAYS', 'الأيام الباقية من العقد', 'Days remaining in the contract'), description_ar: 'من بعد آخر يوم عمل إلى نهاية العقد، والشهر الكامل 30 يومًا. قيمتها 0 إذا كان العقد غير محدد المدة.', description_en: 'From after the last working day to the end of the contract, a whole month as 30 days. 0 for a contract without an end.' },
];
const COMMON = ['BASIC_SALARY', 'SERVICE_YEARS', 'SERVICE_DAYS'];
const KINDS: Record<FormulaKind, { article: string; names: string[] }> = {
  AWARD: { article: '84', names: ['AWARD_WAGE', ...COMMON] },
  RESIGNATION_AWARD: { article: '85', names: ['AWARD_WAGE', ...COMMON] },
  LEAVE_BALANCE: { article: '111', names: ['LEAVE_WAGE', ...COMMON, 'LEAVE_DAYS'] },
  ART_77: { article: '77', names: ['FULL_PACKAGE', ...COMMON, 'FIXED_TERM_CONTRACT', 'REMAINING_CONTRACT_DAYS'] },
};
const ALL = Object.keys(KINDS) as FormulaKind[];

const SIGNS: Record<string, FormulaPart> = {
  '+': { type: 'OPERATOR', name: 'PLUS' },
  '-': { type: 'OPERATOR', name: 'MINUS' },
  '*': { type: 'OPERATOR', name: 'TIMES' },
  '/': { type: 'OPERATOR', name: 'DIVIDED_BY' },
  '>': { type: 'OPERATOR', name: 'MORE' },
  '>=': { type: 'OPERATOR', name: 'MORE_OR_EQUAL' },
  '(': { type: 'OPEN' },
  ')': { type: 'CLOSE' },
  ',': { type: 'COMMA' },
};
/** "LEAVE_WAGE / 30 + #HOUSING" as parts; everything is set apart by a space, and # is before the code of an allowance. */
export const partsOf = (text: string): FormulaPart[] =>
  text.split(' ').map((word) => SIGNS[word] ?? (word.startsWith('#') ? { type: 'ITEM', code: word.slice(1) } : /^\d/.test(word) ? { type: 'NUMBER', value: word } : WORDS.some(({ key }) => key === word) ? ({ type: 'VARIABLE', key: word } as FormulaPart) : ({ type: 'FUNCTION', name: word } as FormulaPart)));

const LAW = { leaveDays: 30, firstRate: '0.5' };
function rulesAs(kind: FormulaKind, { leaveDays, firstRate }: SettlementSettingsDb['rules']): FormulaPart[] {
  const award = `AWARD_WAGE * ( MIN ( SERVICE_YEARS , 5 ) * ${firstRate} + MAX ( SERVICE_YEARS - 5 , 0 ) * 1 )`;
  const texts: Record<FormulaKind, string> = {
    AWARD: award,
    RESIGNATION_AWARD: `${award} * IF ( SERVICE_YEARS >= 10 , 1 , IF ( SERVICE_YEARS > 5 , 2 / 3 , IF ( SERVICE_YEARS >= 2 , 1 / 3 , 0 ) ) )`,
    LEAVE_BALANCE: `LEAVE_WAGE / ${leaveDays} * LEAVE_DAYS`,
    ART_77: 'MAX ( FULL_PACKAGE * 2 , IF ( FIXED_TERM_CONTRACT , FULL_PACKAGE / 30 * REMAINING_CONTRACT_DAYS , FULL_PACKAGE / 30 * 15 * SERVICE_YEARS ) )',
  };
  return partsOf(texts[kind]);
}

const itemsOf = (db: SettlementSettingsDb, off: boolean) => db.allowances.filter(({ code }) => db.off.includes(code) === off).map(({ code, name_ar, name_en }) => ({ code, name_ar, name_en: name_en ?? name_ar }));
const inWords = (db: SettlementSettingsDb, parts: FormulaPart[]) => ({ parts, sentence: sentence(null, '', parts, (code) => [...itemsOf(db, false), ...itemsOf(db, true)].find((one) => one.code === code) ?? { name_ar: '', name_en: '' }, WORDS) });
const wordsOf = (db: SettlementSettingsDb, kind: FormulaKind) => ({ variables: KINDS[kind].names.map((name) => WORDS.find(({ key }) => key === name)!), items: itemsOf(db, false), max_parts: 400, max_depth: 12 });
const exampleOf = (kind: FormulaKind): FormulaSample => ({ monthly_wage: 1_000_000, basic_salary: 700_000, service_days: 2_555, leave_days_x100: kind === 'LEAVE_BALANCE' ? 1_500 : 0, fixed_term: false, remaining_contract_days: 0 });

/** The halalas it gives, or why it gives none. */
function amountOf(parts: readonly FormulaPart[], sample: FormulaSample): { amount: number; problem: null } | { amount: null; problem: keyof typeof STOPPED } {
  const values: Record<string, number> = {
    AWARD_WAGE: sample.monthly_wage / 100,
    LEAVE_WAGE: sample.monthly_wage / 100,
    FULL_PACKAGE: sample.monthly_wage / 100,
    BASIC_SALARY: sample.basic_salary / 100,
    SERVICE_DAYS: sample.service_days,
    SERVICE_YEARS: sample.service_days / 365,
    LEAVE_DAYS: (sample.leave_days_x100 ?? 0) / 100,
    FIXED_TERM_CONTRACT: Number(sample.fixed_term ?? false),
    REMAINING_CONTRACT_DAYS: sample.remaining_contract_days ?? 0,
  };
  const allowance = (code: string) => (sample.allowances?.find((one) => one.code === code)?.amount ?? 0) / 100;
  const { value, stop } = evaluate(parts, (part) => (part.type === 'VARIABLE' ? (values[part.key] ?? 0) : part.type === 'ITEM' ? allowance(part.code) : 0));
  const problem = stop ?? (value < 0 ? 'BELOW_ZERO' : null);
  return problem ? { amount: null, problem } : { amount: Math.round(value * 100), problem: null };
}

const ROUNDING = 2;
/** The first fixed case in which `parts` give less than `least`; `worked`: only where they give an amount. */
function tooLow(kind: FormulaKind, parts: readonly FormulaPart[], least: readonly FormulaPart[], worked: boolean): SettlementFormulaPreview['below_law'] {
  const codes = allowancesOf(parts);
  for (const service_days of [364, 731, 1_826, 2_555, 3_650, 7_300]) {
    for (const [monthly_wage, basic_salary] of [[400_000, 400_000], [1_000_000, 250_000]] as const) {
      // With none of the allowances the formula names, and with each of them alone.
      for (const allowances of [[], ...codes.map((code) => [{ code, amount: monthly_wage - basic_salary }])]) {
        const sample: FormulaSample = { ...exampleOf(kind), monthly_wage, basic_salary, service_days, allowances, ...(kind === 'LEAVE_BALANCE' ? { leave_days_x100: 2_100 } : {}) };
        const given = amountOf(parts, sample);
        const due = amountOf(least, sample).amount ?? 0;
        if (given.amount === null ? !worked : given.amount + ROUNDING < due) return { sample, amount: given.amount, problem: given.problem, least: due };
      }
    }
  }
  return null;
}

function look(db: SettlementSettingsDb, { formula: kind, parts, sample: asked }: SettlementFormulaPreviewInput): SettlementFormulaPreview {
  const problems = problemsOf(parts, { words: wordsOf(db, kind), own: null, items: new Map(itemsOf(db, true).map((one) => [one.code, one])) }).map((one) => ({ ...one, items: [], text_ar: one.code, text_en: one.code }));
  const { sentence: said } = inWords(db, parts);
  if (problems.length > 0) return { valid: false, problems, sentence: said, below_law: null, below_rules: null, example: null };
  const rules = rulesAs(kind, db.rules);
  const sample = asked ?? exampleOf(kind);
  const given = amountOf(parts, sample);
  const due = amountOf(rules, sample).amount ?? 0;
  const law = tooLow(kind, parts, rulesAs(kind, LAW), false);
  const texts = given.problem ? STOPPED[given.problem] : null;
  return {
    valid: law === null,
    problems: [],
    sentence: said,
    below_law: law,
    below_rules: tooLow(kind, parts, rules, true),
    example: { sample, amount: given.amount, problem: given.problem, problem_ar: texts?.[0] ?? null, problem_en: texts?.[1] ?? null, by_rules: due, paid: Math.max(given.amount ?? due, due), raised: given.amount !== null && given.amount + ROUNDING < due },
  };
}

const named = (group: Group) => ({ pay_group_id: group.id, legal_entity_id: group.legal_entity_id, name_ar: group.name_ar, name_en: group.name_en, is_default: group.is_default, active: group.active });

function formulasOf(db: SettlementSettingsDb, group: Group): GroupFormulas {
  const stored = db.versions.get(group.id) ?? [];
  const versions = ALL.flatMap((kind) => {
    const saved = stored.filter(({ formula }) => formula === kind);
    const byDay = saved.map((one, at) => ({ one, at })).sort((a, b) => a.one.effective_from.localeCompare(b.one.effective_from) || a.at - b.at).map(({ one }) => one);
    const own = byDay.map((one, at) => ({ ...one, replaced: byDay[at + 1]?.effective_from === one.effective_from, last: one === saved.at(-1) }));
    const now = versionOn(own, db.today)?.id;
    return own.map((one) => ({ ...one, in_force: one.id === now }));
  });
  return { ...named(group), versions };
}

/** Saved as somebody else would, or before the test. */
export function addFormulaVersion(db: SettlementSettingsDb, groupId: string, { formula, effective_from, parts }: Pick<SettlementFormulaInput, 'formula' | 'effective_from' | 'parts'>) {
  const version: FormulaVersion = { id: `f0f0f0f0-0000-4000-8000-${String(++db.seq).padStart(12, '0')}`, formula, effective_from, stated: parts ? inWords(db, parts) : null, in_force: false, last: true, replaced: false, created_at: new Date().toISOString(), created_by: null };
  db.versions.set(groupId, [...(db.versions.get(groupId) ?? []), version]);
}

function settingsOf(db: SettlementSettingsDb): SettlementSettings {
  const groups = db.groups().map((group): GroupLeavePay => {
    const { basis, codes, version } = db.leavePay.get(group.id) ?? { basis: 'FULL' as const, codes: [], version: 0 };
    const left_out = basis === 'FULL' ? [] : db.allowances.filter(({ code }) => !codes.includes(code));
    return { ...named(group), basis, allowances: db.allowances.filter(({ code }) => codes.includes(code)), left_out, below_full_wage: left_out.some(({ held }) => held), version };
  });
  return { ...db.settings, groups, not_in_effect: db.notInEffect, may_change: db.mayChange };
}

export function createSettlementSettingsHandlers(db: SettlementSettingsDb): RequestHandler[] {
  const forbidden = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'mock', request_id: 'mock-request', details: [] } }, { status: 403 });
  const stale = (field: string) => refused(409, { field, code: 'STALE_VERSION' });
  const groupOf = (id: unknown) => db.groups().find((group) => group.id === id);
  const namedOff = () => itemsOf(db, true).filter(({ code }) => [...db.versions.values()].some((versions) => versions.some(({ stated }) => allowancesOf(stated?.parts ?? []).includes(code))));
  const all = () => ({
    ...(namedOff().length > 0 ? { items_off: namedOff() } : {}),
    formulas: ALL.map((kind): SettlementFormulaBase => ({ formula: kind, article: KINDS[kind].article, words: wordsOf(db, kind), rules_formula: inWords(db, rulesAs(kind, db.rules)), sample: exampleOf(kind) })),
    groups: db.groups().map((group) => formulasOf(db, group)),
    in_effect: true,
    may_change: db.mayChange,
  });
  return [
    http.get('*/v1/eos/settlement-settings', () => (db.mayRead ? HttpResponse.json(settingsOf(db)) : forbidden())),
    http.put('*/v1/eos/settlement-settings', async ({ request }) => {
      if (!db.mayChange) return forbidden();
      const { expected_version, ...wanted } = (await request.json()) as SettlementSettingsInput;
      if (wanted.advance_min_days !== null && (wanted.advance_min_days < 1 || wanted.advance_min_days > 31)) return refused(400, { field: 'advance_min_days', code: 'OUT_OF_RANGE' });
      if (expected_version !== db.settings.version) return stale('expected_version');
      db.settings = { ...wanted, version: expected_version + 1 };
      return HttpResponse.json(settingsOf(db));
    }),
    http.put('*/v1/eos/settlement-settings/groups/:id', async ({ request, params }) => {
      if (!db.mayChange) return forbidden();
      if (!groupOf(params.id)) return refused(404);
      const { basis, allowance_codes: codes, expected_version } = (await request.json()) as GroupLeavePayInput;
      if (basis === 'BASIC_PLUS' ? codes.length === 0 : codes.length > 0) return refused(400, { field: 'allowance_codes', code: basis === 'FULL' ? 'NOT_ALLOWED' : 'REQUIRED' });
      if (expected_version !== (db.leavePay.get(String(params.id))?.version ?? 0)) return stale('expected_version');
      db.leavePay.set(String(params.id), { basis, codes, version: expected_version + 1 });
      return HttpResponse.json(settingsOf(db));
    }),
    http.get('*/v1/eos/settlement-formulas', () => (db.mayRead ? HttpResponse.json(all()) : forbidden())),
    http.post('*/v1/eos/settlement-formulas/preview', async ({ request }) => (db.mayRead ? HttpResponse.json(look(db, (await request.json()) as SettlementFormulaPreviewInput)) : forbidden())),
    http.post('*/v1/eos/settlement-formulas/groups/:id', async ({ request, params }) => {
      if (!db.mayChange) return forbidden();
      const group = groupOf(params.id);
      if (!group) return refused(404);
      const input = (await request.json()) as SettlementFormulaInput;
      const own = versionsOf(formulasOf(db, group), input.formula);
      if ((own.find(({ last }) => last)?.id ?? null) !== input.expected_last_id) return stale('expected_last_id');
      if (input.parts) {
        const { problems, below_law: law } = look(db, { formula: input.formula, parts: input.parts });
        if (problems.length > 0) return refused(400, ...problems.map(({ at, code }) => ({ field: at === null ? 'parts' : `parts.${at}`, code })));
        if (law) return refused(400, { field: 'parts', code: law.amount === null ? 'CANNOT_BE_WORKED_OUT' : 'BELOW_LEGAL_MINIMUM' });
      } else if (!versionOn(own, input.effective_from)?.stated) return refused(400, { field: 'parts', code: 'NOTHING_TO_END' });
      addFormulaVersion(db, group.id, input);
      return HttpResponse.json(formulasOf(db, group));
    }),
  ];
}
