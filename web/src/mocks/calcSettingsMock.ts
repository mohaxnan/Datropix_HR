import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayrollDb } from './payrollHandlers';

/**
 * Payroll calculation settings as `backend/crates/payroll/src/calculation_settings.rs` (T-0251 S1): the company
 * default and one scope per pay group; a value not stated is inherited (group -> company -> built in). Only the
 * offered values are taken (400 NOT_OFFERED on the field); today the server offers the built-in ones only, and both ways to show the days before joining and those of annual leave, and both ways to pay a salary change inside the month. A save
 * replaces everything the scope stated.
 */

type Settings = Schemas['CalculationSettings'];
type Input = Schemas['CalculationSettingsInput'];
type DayBasis = Schemas['DayBasis'];
type Proration = Schemas['Proration'];
type Joiner = Schemas['JoinerDifference'];
type PaidLeave = Schemas['PaidLeaveDifference'];
type SalaryChange = Schemas['SalaryChangeInMonth'];
type Stated = { day_basis: DayBasis | null; proration: Proration | null; joiner_difference: Joiner | null; /** Left out = not stated. */ paid_leave_difference?: PaidLeave | null; salary_change_in_month?: SalaryChange | null };

/** The values of a company that never opened the settings (`DayRules::default`). */
const BUILT_IN = { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', joiner_difference: 'IN_PAY', paid_leave_difference: 'IN_PAY', salary_change_in_month: 'WHOLE_MONTH' } as const satisfies Schemas['DayRules'];
const NOTHING: Stated = { day_basis: null, proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null };

export interface CalcSettingsMock {
  company: Stated;
  /** What each pay group states, by its id. */
  groups: Map<string, Stated>;
  /** What can be chosen (the server's `OFFERED_DAY_BASES` / `OFFERED_PRORATIONS`); a test may offer more. */
  offeredDayBases: DayBasis[];
  offeredProrations: Proration[];
  offeredJoinerDifferences: Joiner[];
  offeredPaidLeaveDifferences: PaidLeave[];
  offeredSalaryChanges: SalaryChange[];
  /** false = the caller does not hold `payroll.run.read` (403 on a read). */
  readAllowed: boolean;
  /** false = the caller does not hold `payroll.component.manage` (403 on a change). */
  changeAllowed: boolean;
  /** Every body a change was asked with, the latest last. */
  saved: Array<{ pay_group_id: string | null; input: Input }>;
}

const stores = new WeakMap<PayrollDb, CalcSettingsMock>();

export function calcSettingsOf(db: PayrollDb): CalcSettingsMock {
  let store = stores.get(db);
  if (!store) {
    store = {
      company: { ...NOTHING },
      groups: new Map(),
      offeredDayBases: [BUILT_IN.day_basis],
      offeredProrations: [BUILT_IN.proration],
      offeredJoinerDifferences: ['IN_PAY', 'OWN_LINES'],
      offeredPaidLeaveDifferences: ['IN_PAY', 'OWN_LINES'],
      offeredSalaryChanges: ['WHOLE_MONTH', 'FROM_ITS_DAY'],
      readAllowed: true,
      changeAllowed: true,
      saved: [],
    };
    stores.set(db, store);
  }
  return store;
}

function answer(store: CalcSettingsMock, payGroupId: string | null): Settings {
  const own = payGroupId ? (store.groups.get(payGroupId) ?? NOTHING) : store.company;
  return {
    pay_group_id: payGroupId,
    day_basis: own.day_basis ?? store.company.day_basis ?? BUILT_IN.day_basis,
    day_basis_inherited: own.day_basis === null,
    proration: own.proration ?? store.company.proration ?? BUILT_IN.proration,
    proration_inherited: own.proration === null,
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
    offered_prorations: [...store.offeredProrations],
  };
}

/** The day rules a run of the group takes when it is opened. */
export function dayRulesOf(db: PayrollDb, payGroupId: string): Schemas['DayRules'] {
  const { day_basis, proration, joiner_difference, paid_leave_difference, salary_change_in_month } = answer(calcSettingsOf(db), payGroupId);
  return { day_basis, proration, joiner_difference, paid_leave_difference, salary_change_in_month };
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
    return HttpResponse.json(answer(store, payGroupId));
  };

  const change = async (request: Request, payGroupId: string | null) => {
    const input = (await request.json()) as Input;
    const stated: Stated = { day_basis: input.day_basis ?? null, proration: input.proration ?? null, joiner_difference: input.joiner_difference ?? null, paid_leave_difference: input.paid_leave_difference ?? null, salary_change_in_month: input.salary_change_in_month ?? null };
    // The server's order: the offered values first, then the right, then the group.
    if (stated.day_basis && !store.offeredDayBases.includes(stated.day_basis)) return error(400, 'VALIDATION_FAILED', [{ field: 'day_basis', code: 'NOT_OFFERED' }]);
    if (stated.proration && !store.offeredProrations.includes(stated.proration)) return error(400, 'VALIDATION_FAILED', [{ field: 'proration', code: 'NOT_OFFERED' }]);
    if (stated.joiner_difference && !store.offeredJoinerDifferences.includes(stated.joiner_difference)) return error(400, 'VALIDATION_FAILED', [{ field: 'joiner_difference', code: 'NOT_OFFERED' }]);
    if (stated.paid_leave_difference && !store.offeredPaidLeaveDifferences.includes(stated.paid_leave_difference)) return error(400, 'VALIDATION_FAILED', [{ field: 'paid_leave_difference', code: 'NOT_OFFERED' }]);
    if (stated.salary_change_in_month && !store.offeredSalaryChanges.includes(stated.salary_change_in_month)) return error(400, 'VALIDATION_FAILED', [{ field: 'salary_change_in_month', code: 'NOT_OFFERED' }]);
    if (!store.changeAllowed) return error(403, 'FORBIDDEN');
    if (payGroupId && !known(payGroupId)) return error(404, 'NOT_FOUND');
    store.saved.push({ pay_group_id: payGroupId, input });
    if (payGroupId) store.groups.set(payGroupId, stated);
    else store.company = stated;
    return HttpResponse.json(answer(store, payGroupId));
  };

  return [
    http.get('*/v1/payroll/calculation-settings', () => read(null)),
    http.put('*/v1/payroll/calculation-settings', ({ request }) => change(request, null)),
    http.get('*/v1/payroll/pay-groups/:groupId/calculation-settings', ({ params }) => read(String(params.groupId))),
    http.put('*/v1/payroll/pay-groups/:groupId/calculation-settings', ({ params, request }) => change(request, String(params.groupId))),
  ];
}
