import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { payGroupsOf } from './payGroupsMock';
import type { PayrollDb } from './payrollHandlers';

/**
 * Payroll calculation settings as `backend/crates/payroll/src/calculation_settings.rs` (T-0251 S1): the company
 * default and one scope per pay group; a value not stated is inherited (group -> company -> built in). Only the
 * offered values are taken (400 NOT_OFFERED on the field); today the server offers four day bases, two ways to pay a part month (one of them with four ways to count the worked days), and both ways to show the days before joining and those of annual leave, and both ways to pay a salary change inside the month. A save
 * replaces everything the scope stated.
 */

type Settings = Schemas['CalculationSettings'];
type Input = Schemas['CalculationSettingsInput'];
type DayBasis = Schemas['DayBasis'];
type Proration = Schemas['Proration'];
type Joiner = Schemas['JoinerDifference'];
type PaidLeave = Schemas['PaidLeaveDifference'];
type SalaryChange = Schemas['SalaryChangeInMonth'];
type WorkedDays = Schemas['WorkedDays'];
type Stated = { day_basis: DayBasis | null; proration: Proration | null; joiner_difference: Joiner | null; /** Left out = not stated. */ paid_leave_difference?: PaidLeave | null; salary_change_in_month?: SalaryChange | null; /** Goes with BY_PARTS; left out = the calendar. */ worked_days?: WorkedDays | null };

/** The values of a company that never opened the settings (`DayRules::default`). */
const BUILT_IN = { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', joiner_difference: 'IN_PAY', paid_leave_difference: 'IN_PAY', salary_change_in_month: 'WHOLE_MONTH' } as const satisfies Schemas['DayRules'];
const CALENDAR: WorkedDays = { by: 'CALENDAR', days: null };
const fixed = (days: number): WorkedDays => ({ by: 'FIXED', days });
const NOTHING: Stated = { day_basis: null, proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null };

export interface CalcSettingsMock {
  company: Stated;
  /** What each pay group states, by its id. */
  groups: Map<string, Stated>;
  /** What can be chosen (the server's `OFFERED_DAY_BASES` / `OFFERED_PRORATIONS`); a test may offer more. */
  offeredDayBases: DayBasis[];
  offeredProrations: Proration[];
  offeredWorkedDays: WorkedDays[];
  offeredJoinerDifferences: Joiner[];
  offeredPaidLeaveDifferences: PaidLeave[];
  offeredSalaryChanges: SalaryChange[];
  /** false = the caller does not hold `payroll.run.read` (403 on a read). */
  readAllowed: boolean;
  /** false = the caller does not hold `payroll.component.manage` (403 on a change). */
  changeAllowed: boolean;
  /** How often each scope was changed, by its group ('' = the company). */
  versions: Map<string, number>;
  /** Every body a change was asked with, the latest last. */
  saved: Array<{ pay_group_id: string | null; input: Input }>;
  /** Every example that was asked for. */
  previews: Array<Schemas['CalculationPreviewInput']>;
}

const stores = new WeakMap<PayrollDb, CalcSettingsMock>();

export function calcSettingsOf(db: PayrollDb): CalcSettingsMock {
  let store = stores.get(db);
  if (!store) {
    store = {
      company: { ...NOTHING },
      groups: new Map(),
      offeredDayBases: ['DAYS_30', 'CALENDAR_DAYS', 'DAYS_24', 'DAYS_26'],
      offeredProrations: [BUILT_IN.proration, 'BY_PARTS'],
      offeredWorkedDays: [CALENDAR, fixed(24), fixed(26), fixed(30)],
      offeredJoinerDifferences: ['IN_PAY', 'OWN_LINES'],
      offeredPaidLeaveDifferences: ['IN_PAY', 'OWN_LINES'],
      offeredSalaryChanges: ['WHOLE_MONTH', 'FROM_ITS_DAY'],
      readAllowed: true,
      changeAllowed: true,
      versions: new Map(),
      saved: [],
      previews: [],
    };
    stores.set(db, store);
  }
  return store;
}

/** As `DayBasisChoice::of`: what the wage is divided by, and the limit of 1 / 30. */
function choiceOf(day_basis: DayBasis): Schemas['DayBasisChoice'] {
  const fixed = { DAYS_30: 30, DAYS_24: 24, DAYS_26: 26, CALENDAR_DAYS: null }[day_basis];
  const by_month = [28, 29, 30, 31].map((days_in_month) => {
    const chosen = fixed ?? days_in_month;
    return { days_in_month, chosen, taken_off: Math.max(chosen, 30), added: Math.min(chosen, 30) };
  });
  const months = by_month.filter(({ chosen }) => chosen < 30).map(({ days_in_month }) => days_in_month);
  return { day_basis, day_cost: { deducted_above_thirtieth: months.length > 0, months, by_month } };
}

const refusesDays = (store: CalcSettingsMock, proration: Proration | null, worked: WorkedDays | null | undefined) =>
  !!worked && !(store.offeredWorkedDays.some(({ by, days }) => by === worked.by && days === worked.days) && (proration === 'BY_PARTS' || worked.by === 'CALENDAR'));
const isPairRefused = (proration: Proration | null, basis: DayBasis | null) => proration === 'BY_PARTS' && (basis === 'DAYS_24' || basis === 'DAYS_26');

/** As `examples_of` there and `PaidPart::of` in calc.rs: what joiners and leavers of one month are paid. */
function examplesOf({ day_basis, proration, worked_days, monthly_wage: wage }: Schemas['CalculationPreviewInput'], month_days: number): Schemas['PreviewExample'][] {
  const of = proration === 'CALENDAR_DAYS' || day_basis === 'CALENDAR_DAYS' ? month_days : Number(day_basis.slice(5));
  const part = (what: 'JOINER' | 'LEAVER' | 'FULL_MONTH', day: number | null, before: number, employed: number): Schemas['PreviewExample'] => {
    const fixedTo = proration === 'BY_PARTS' ? (worked_days?.days ?? null) : null;
    const days = fixedTo === 30 && before > 0 ? Math.max(1, 30 - before) : Math.min(employed, fixedTo ?? employed);
    const counted = employed === month_days ? of : Math.min(days, of);
    const raised = counted * month_days < employed * of;
    const by_calendar = Math.round((wage * employed) / month_days);
    return { case: what, month_days, day, employed_days: employed, paid: raised ? by_calendar : Math.round((wage * counted) / of), by_calendar, raised };
  };
  return [
    part('FULL_MONTH', null, 0, month_days),
    ...[2, 16, month_days].map((day) => part('JOINER', day, day - 1, month_days - day + 1)),
    ...[1, 15, month_days - 1].map((day) => part('LEAVER', day, 0, day)),
  ];
}

/** The open runs that were never locked, of the group or of every one. */
function openRunsOf(db: PayrollDb, store: CalcSettingsMock, payGroupId: string | null): Schemas['OpenRunOfSettings'][] {
  const groups = payGroupsOf(db).groups;
  return db.runs
    .filter((run) => (run.status === 'DRAFT' || run.status === 'CALCULATED') && !run.locked_at && run.pay_group_id && (!payGroupId || run.pay_group_id === payGroupId))
    .sort((a, b) => b.month.localeCompare(a.month))
    .map((run) => {
      const group = groups.find(({ id }) => id === run.pay_group_id);
      const own = payGroupId ? undefined : store.groups.get(run.pay_group_id!);
      return {
        run_id: run.id,
        month: run.month,
        pay_group_id: run.pay_group_id!,
        pay_group_name_ar: group?.name_ar ?? '',
        pay_group_name_en: group?.name_en ?? null,
        status: run.status,
        is_trial: run.is_trial ?? false,
        follows_day_basis: !own?.day_basis,
        follows_proration: !own?.proration,
      };
    });
}

function answer(db: PayrollDb, payGroupId: string | null): Settings {
  const store = calcSettingsOf(db);
  const own = payGroupId ? (store.groups.get(payGroupId) ?? NOTHING) : store.company;
  return {
    pay_group_id: payGroupId,
    day_basis: own.day_basis ?? store.company.day_basis ?? BUILT_IN.day_basis,
    day_basis_inherited: own.day_basis === null,
    proration: own.proration ?? store.company.proration ?? BUILT_IN.proration,
    proration_inherited: own.proration === null,
    // Inherited with the proration.
    worked_days: (own.proration ? own.worked_days : store.company.proration ? store.company.worked_days : null) ?? CALENDAR,
    offered_worked_days: [...store.offeredWorkedDays],
    joiner_difference: own.joiner_difference ?? store.company.joiner_difference ?? BUILT_IN.joiner_difference,
    joiner_difference_inherited: own.joiner_difference === null,
    paid_leave_difference: own.paid_leave_difference ?? store.company.paid_leave_difference ?? BUILT_IN.paid_leave_difference,
    paid_leave_difference_inherited: (own.paid_leave_difference ?? null) === null,
    salary_change_in_month: own.salary_change_in_month ?? store.company.salary_change_in_month ?? BUILT_IN.salary_change_in_month,
    salary_change_in_month_inherited: (own.salary_change_in_month ?? null) === null,
    offered_salary_changes_in_month: [...store.offeredSalaryChanges],
    offered_paid_leave_differences: [...store.offeredPaidLeaveDifferences],
    offered_joiner_differences: [...store.offeredJoinerDifferences],
    offered_day_bases: [...store.offeredDayBases],
    day_basis_choices: store.offeredDayBases.map(choiceOf),
    open_runs: openRunsOf(db, store, payGroupId),
    version: store.versions.get(payGroupId ?? '') ?? 0,
    offered_prorations: [...store.offeredProrations],
  };
}

/** The day rules a run of the group takes when it is opened. */
export function dayRulesOf(db: PayrollDb, payGroupId: string): Schemas['DayRules'] {
  const { day_basis, proration, worked_days, joiner_difference, paid_leave_difference, salary_change_in_month } = answer(db, payGroupId);
  return { day_basis, proration, worked_days, joiner_difference, paid_leave_difference, salary_change_in_month };
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

/** `known` = the company has a pay group of this id (404 otherwise). */
export function createCalcSettingsHandlers(db: PayrollDb, known: (payGroupId: string) => boolean): RequestHandler[] {
  const store = calcSettingsOf(db);

  const read = (payGroupId: string | null) => {
    if (!store.readAllowed) return error(403, 'FORBIDDEN');
    if (payGroupId && !known(payGroupId)) return error(404, 'NOT_FOUND');
    return HttpResponse.json(answer(db, payGroupId));
  };

  const change = async (request: Request, payGroupId: string | null) => {
    const input = (await request.json()) as Input;
    const stated: Stated = { day_basis: input.day_basis ?? null, proration: input.proration ?? null, joiner_difference: input.joiner_difference ?? null, paid_leave_difference: input.paid_leave_difference ?? null, salary_change_in_month: input.salary_change_in_month ?? null, ...(input.worked_days ? { worked_days: input.worked_days } : {}) };
    // The server's order: the offered values first, then the right, then the group.
    if (stated.day_basis && !store.offeredDayBases.includes(stated.day_basis)) return error(400, 'VALIDATION_FAILED', [{ field: 'day_basis', code: 'NOT_OFFERED' }]);
    if (stated.proration && !store.offeredProrations.includes(stated.proration)) return error(400, 'VALIDATION_FAILED', [{ field: 'proration', code: 'NOT_OFFERED' }]);
    if (refusesDays(store, stated.proration, stated.worked_days)) return error(400, 'VALIDATION_FAILED', [{ field: 'worked_days', code: 'NOT_OFFERED' }]);
    if (stated.joiner_difference && !store.offeredJoinerDifferences.includes(stated.joiner_difference)) return error(400, 'VALIDATION_FAILED', [{ field: 'joiner_difference', code: 'NOT_OFFERED' }]);
    if (stated.paid_leave_difference && !store.offeredPaidLeaveDifferences.includes(stated.paid_leave_difference)) return error(400, 'VALIDATION_FAILED', [{ field: 'paid_leave_difference', code: 'NOT_OFFERED' }]);
    if (stated.salary_change_in_month && !store.offeredSalaryChanges.includes(stated.salary_change_in_month)) return error(400, 'VALIDATION_FAILED', [{ field: 'salary_change_in_month', code: 'NOT_OFFERED' }]);
    if (!store.changeAllowed) return error(403, 'FORBIDDEN');
    if (payGroupId && !known(payGroupId)) return error(404, 'NOT_FOUND');
    const scope = payGroupId ?? '';
    const version = store.versions.get(scope) ?? 0;
    if (input.expected_version != null && input.expected_version !== version) return error(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
    const company = payGroupId ? store.company : stated;
    const scopes = [company, ...[...store.groups].filter(([id]) => id !== payGroupId).map(([, one]) => one), ...(payGroupId ? [stated] : [])];
    if (scopes.some((one) => isPairRefused(one.proration ?? company.proration, one.day_basis ?? company.day_basis))) return error(400, 'VALIDATION_FAILED', [{ field: 'proration', code: 'PAIR_NOT_OFFERED' }]);
    store.versions.set(scope, version + 1);
    store.saved.push({ pay_group_id: payGroupId, input });
    if (payGroupId) store.groups.set(payGroupId, stated);
    else store.company = stated;
    // One not calculated yet has the new rules at once; a calculated one takes them when it is calculated again.
    for (const { run_id } of openRunsOf(db, store, payGroupId)) {
      const run = db.runs.find(({ id }) => id === run_id)!;
      const { day_basis, proration, worked_days } = dayRulesOf(db, run.pay_group_id!);
      const days = (rules: Schemas['DayRules'] | null | undefined) => rules?.worked_days?.days ?? null;
      if (run.day_rules?.day_basis === day_basis && run.day_rules.proration === proration && days(run.day_rules) === (worked_days?.days ?? null)) continue;
      if (run.status === 'DRAFT') run.day_rules = { ...run.day_rules!, day_basis, proration, worked_days };
      else run.needs_recalculation = true;
    }
    return HttpResponse.json(answer(db, payGroupId));
  };

  const preview = async (request: Request) => {
    const input = (await request.json()) as Schemas['CalculationPreviewInput'];
    if (!store.readAllowed) return error(403, 'FORBIDDEN');
    if (!store.offeredProrations.includes(input.proration)) return error(400, 'VALIDATION_FAILED', [{ field: 'proration', code: 'NOT_OFFERED' }]);
    if (refusesDays(store, input.proration, input.worked_days)) return error(400, 'VALIDATION_FAILED', [{ field: 'worked_days', code: 'NOT_OFFERED' }]);
    if (isPairRefused(input.proration, input.day_basis)) return error(400, 'VALIDATION_FAILED', [{ field: 'proration', code: 'PAIR_NOT_OFFERED' }]);
    store.previews.push(input);
    return HttpResponse.json({ examples: [28, 30, 31].flatMap((days) => examplesOf(input, days)) } satisfies Schemas['CalculationPreview']);
  };

  return [
    http.post('*/v1/payroll/calculation-settings/preview', ({ request }) => preview(request)),
    http.get('*/v1/payroll/calculation-settings', () => read(null)),
    http.put('*/v1/payroll/calculation-settings', ({ request }) => change(request, null)),
    http.get('*/v1/payroll/pay-groups/:groupId/calculation-settings', ({ params }) => read(String(params.groupId))),
    http.put('*/v1/payroll/pay-groups/:groupId/calculation-settings', ({ params, request }) => change(request, String(params.groupId))),
  ];
}
