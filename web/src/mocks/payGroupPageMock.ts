import type { Schemas } from '@datropix/api-client';
import { daysBetween } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { isMonth } from '@/modules/payroll/paths';
import type { PayrollRun } from '@/modules/payroll/payrollTypes';
import { defaultGroupOf, groupIdOfRun, groupOfEmployee, payGroupsOf } from './payGroupsMock';
import { storedDetails } from './payrollDetailsMock';
import { paidTo } from './payrollExportMock';
import { type PayrollDb, contractOf } from './payrollHandlers';

/**
 * The reads and the settings behind the page of one pay group (T-0280 S1), as `pay_group_members.rs`,
 * `pay_group_settings.rs` and the candidates of `pay_group_people.rs` answer them: the same months, orders and refusals.
 */

type Settings = Schemas['PayGroupSettings'];
type SettingsInput = Schemas['PayGroupSettingsInput'];
type Employee = PayrollDb['people']['employees'][number];
/** What a group chose; untouched it behaves as before there was a choice. */
export type GroupSettingsMock = Pick<Settings, 'version' | 'pay_day' | 'attendance_source' | 'payslip_sharing'> & {
  cutoff_day: number | null;
  /** The last day set by hand for one month (T-0288). */
  windows: Record<string, string>;
};

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}
const invalid = (field: string, code: string) => error(400, 'VALIDATION_FAILED', [{ field, code }]);

export function groupSettingsOf(db: PayrollDb, groupId: string): GroupSettingsMock {
  const { settings } = payGroupsOf(db);
  const own = settings.get(groupId) ?? { version: 1, pay_day: null, cutoff_day: null, windows: {}, attendance_source: null, payslip_sharing: { enabled: true, share_after_days: null, email: true } };
  settings.set(groupId, own);
  return own;
}

/** The pay day in a month: its last day when the month is shorter (as the server's `pay_date`). */
export function payDateIn(month: string, payDay: number | null): string | null {
  if (payDay === null) return null;
  const last = new Date(`${shiftMonth(month, 1)}-01T00:00:00Z`);
  last.setUTCDate(0);
  return `${month}-${String(Math.min(payDay, last.getUTCDate())).padStart(2, '0')}`;
}

/** An open run shows the pay day its group has today and no day of sharing; a locked one keeps what the lock wrote. */
function datesOfRuns(db: PayrollDb): void {
  for (const run of [...db.runs].sort((a, b) => a.month.localeCompare(b.month))) {
    windowOfRun(db, run);
    if (run.status !== 'LOCKED') Object.assign(run, { pay_date: payDateIn(run.month, groupSettingsOf(db, groupIdOfRun(db, run)).pay_day), payslips_shared_from: null });
    else Object.assign(run, { pay_date: run.pay_date ?? null, payslips_shared_from: run.payslips_shared_from ?? null });
  }
}

/** What the lock writes on the run (as the server's `at_lock`): the day only when it is after today. */
export function writeDatesAtLock(db: PayrollDb, run: PayrollRun): void {
  const own = groupSettingsOf(db, groupIdOfRun(db, run));
  const payDate = payDateIn(run.month, own.pay_day);
  const days = own.payslip_sharing.share_after_days;
  const day = new Date(`${payDate ?? db.today}T00:00:00Z`);
  day.setUTCDate(day.getUTCDate() + (days ?? 0));
  const shared = day.toISOString().slice(0, 10);
  Object.assign(run, { pay_date: payDate, payslips_shared_from: days !== null && shared > db.today ? shared : null });
}

const nextDay = (date: string) => new Date(Date.parse(`${date}T00:00:00Z`) + 86_400_000).toISOString().slice(0, 10);

/** Its live runs, the latest month first. */
const liveRuns = (db: PayrollDb, groupId: string) => db.runs.filter((run) => !run.is_trial && groupIdOfRun(db, run) === groupId).sort((a, b) => b.month.localeCompare(a.month));

/** The days a month without a run would count (as `windows.rs`): from the day after the month before, when that had a run. */
export function windowsFrom(db: PayrollDb, groupId: string, month: string, count: number, cutoff = groupSettingsOf(db, groupId).cutoff_day): Array<Schemas['PayGroupWindow']> {
  const { windows } = groupSettingsOf(db, groupId);
  const before = liveRuns(db, groupId).find((run) => run.month === shiftMonth(month, -1));
  let from = before ? nextDay(before.attendance_window?.to ?? before.period_end) : `${month}-01`;
  return Array.from({ length: count }, (_, index) => {
    const of = shiftMonth(month, index);
    const to = windows[of] ?? payDateIn(of, cutoff ?? 31)!;
    const one = { month: of, from, to, days: daysBetween(from, to) + 1, set_by_hand: of in windows };
    from = nextDay(to);
    return one;
  });
}

/** The days of a run are set when it is opened. */
export function windowOfRun(db: PayrollDb, run: PayrollRun): Schemas['AttendanceWindow'] {
  if (!run.attendance_window) {
    const [{ from, to }] = windowsFrom(db, groupIdOfRun(db, run), run.month, 1) as [Schemas['PayGroupWindow']];
    run.attendance_window = { from, to };
  }
  return run.attendance_window;
}

function nextWindow(db: PayrollDb, groupId: string): Schemas['PayGroupWindow'] {
  const open = liveRuns(db, groupId)[0];
  if (!open || open.status === 'LOCKED' || open.status === 'SKIPPED') return windowsFrom(db, groupId, nextMonth(db, groupId), 1)[0]!;
  const { from, to } = windowOfRun(db, open);
  return { month: open.month, from, to, days: daysBetween(from, to) + 1, set_by_hand: open.month in groupSettingsOf(db, groupId).windows };
}

function settingsView(db: PayrollDb, groupId: string): Settings {
  const store = payGroupsOf(db);
  const { version, pay_day, cutoff_day, attendance_source, payslip_sharing } = structuredClone(groupSettingsOf(db, groupId));
  return { pay_group_id: groupId, version, pay_day, cutoff_day, attendance_source, payslip_sharing, next_window: nextWindow(db, groupId), company_attendance_source: store.companySource, email_ready: store.emailReady, may_change: store.settingsAllowed };
}

/** Whom the cursor names is the last one shown; when he is no longer in the list the reader begins again. */
function pageOf<T>(items: readonly T[], query: URLSearchParams, id: (item: T) => string) {
  const cursor = query.get('cursor');
  const limit = Number(query.get('limit') ?? 50);
  const at = cursor ? items.findIndex((item) => id(item) === cursor) : -1;
  if (cursor && at < 0) return null;
  const rest = items.slice(at + 1);
  const shown = rest.slice(0, limit);
  const more = rest.length > limit;
  return { items: shown, page: { has_more: more, next_cursor: more ? id(shown.at(-1)!) : null } };
}

const finds = (query: URLSearchParams, texts: readonly string[]) => {
  const wanted = (query.get('q') ?? '').trim().toLowerCase();
  return texts.some((text) => text.toLowerCase().includes(wanted));
};
const refOf = ({ id, employee_code, full_name_ar, full_name_en }: Employee) => ({ id, employee_code, full_name_ar, full_name_en });

/** The month the group runs next: that of its latest live run while it is open, else the one after it. */
function nextMonth(db: PayrollDb, groupId: string): string {
  const latest = db.runs.filter((run) => !run.is_trial && groupIdOfRun(db, run) === groupId).sort((a, b) => b.month.localeCompare(a.month))[0];
  if (!latest) return monthOf(db.today);
  return latest.status === 'LOCKED' || latest.status === 'SKIPPED' ? shiftMonth(latest.month, 1) : latest.month;
}

const movesOf = (db: PayrollDb, employeeId: string) => payGroupsOf(db).members.filter((row) => row.employee_id === employeeId).sort((a, b) => a.from_month.localeCompare(b.from_month));

/** The first month from `month` on that a move is accepted for, or why there is none (as `movable_from` and `not_movable`). */
function movableFrom(db: PayrollDb, employee: Employee, month: string, old: string, target: string): Pick<Schemas['PayGroupPerson'], 'movable_from' | 'not_movable'> {
  const next = movesOf(db, employee.id).find((row) => row.from_month > month)?.from_month;
  const first = db.runs
    .filter((run) => run.month >= month)
    .filter((run) => {
      const group = groupIdOfRun(db, run);
      return ([old, target].includes(group) && (!next || run.month < next)) || (group === target && !run.is_trial);
    })
    .reduce((last, run) => (shiftMonth(run.month, 1) > last ? shiftMonth(run.month, 1) : last), month);
  const why = next && first >= next ? 'LATER_MOVE' : employee.end_date && employee.end_date < `${first}-01` ? 'LEAVES_BEFORE' : null;
  return { movable_from: why ? null : first, not_movable: why };
}

/** The filters of the list and what each finds a person by, in his record of today; the rest are ids of the company. */
const FIXED_VALUES: Record<string, readonly string[]> = { employment_type: ['FULL_TIME', 'PART_TIME'], payment_method: ['BANK_TRANSFER', 'NO_BANK_ACCOUNT', 'CASH'], insurance: ['REGISTERED', 'NOT_REGISTERED'] };
function filterBy(db: PayrollDb, query: URLSearchParams): { found: (one: Employee) => boolean } | { refused: ReturnType<typeof invalid> } {
  const ids: Record<string, readonly string[]> = {
    org_unit_id: db.people.orgUnits.map(({ id }) => id),
    work_location_id: db.people.job.locations.map(({ id }) => id),
    business_unit_id: db.people.catalogues.units.map(({ id }) => id),
  };
  const wanted = [...Object.keys(FIXED_VALUES), ...Object.keys(ids), 'nationality'].filter((name) => query.has(name)).map((name) => [name, query.get(name)!.split(',')] as const);
  for (const [name, values] of wanted) {
    if (values.length > 100) return { refused: invalid(name, 'TOO_MANY') };
    const known = FIXED_VALUES[name]?.includes.bind(FIXED_VALUES[name]) ?? ((value: string) => value === 'NONE' || (ids[name]?.includes(value) ?? (value === 'NON_SAUDI' || /^[A-Z]{3}$/.test(value))));
    if (!values.every((value) => known(value))) return { refused: invalid(name, 'INVALID_VALUE') };
  }
  return {
    found: (one) => {
      const to = paidTo(db, one.id);
      const own: Record<string, string | null> = {
        org_unit_id: one.org_unit_id ?? null,
        work_location_id: db.people.job.places.get(one.id) ?? null,
        business_unit_id: one.business_unit_id ?? null,
        nationality: one.nationality ?? null,
        employment_type: contractOf(db, one.id)?.employment_kind ?? 'FULL_TIME',
        payment_method: to === 'CASH' ? 'CASH' : to === 'MISSING_ACCOUNT' ? 'NO_BANK_ACCOUNT' : 'BANK_TRANSFER',
        insurance: storedDetails(db.people, one.id).gosi_registered_wage === null ? 'NOT_REGISTERED' : 'REGISTERED',
      };
      return wanted.every(([name, values]) => values.some((value) => value === (own[name] ?? 'NONE') || (value === 'NON_SAUDI' && own[name] !== null && own[name] !== 'SAU')));
    },
  };
}

export function createPayGroupPageHandlers(db: PayrollDb): RequestHandler[] {
  const store = payGroupsOf(db);
  const find = (id: unknown) => store.groups.find((group) => group.id === String(id));
  return [
    http.all('*/v1/payroll/*', () => {
      datesOfRuns(db);
      return undefined;
    }),
    http.get('*/v1/payroll/pay-groups/:groupId/settings', ({ params }) => {
      if (!store.readAllowed) return error(403, 'FORBIDDEN');
      const group = find(params.groupId);
      return group ? HttpResponse.json(settingsView(db, group.id)) : error(404, 'NOT_FOUND');
    }),
    http.put('*/v1/payroll/pay-groups/:groupId/settings', async ({ params, request }) => {
      const input = (await request.json()) as SettingsInput;
      if (!store.settingsAllowed) return error(403, 'FORBIDDEN');
      // A field that is left out is refused, also one that may be null.
      const missing = (['pay_day', 'attendance_source', 'payslip_sharing', 'expected_version'] as const).find((field) => !(field in input));
      if (missing || !('share_after_days' in input.payslip_sharing)) return error(400, 'VALIDATION_FAILED');
      const { pay_day, attendance_source, payslip_sharing } = input;
      if (pay_day !== null && (pay_day < 1 || pay_day > 31)) return invalid('pay_day', 'OUT_OF_RANGE');
      const days = payslip_sharing.share_after_days;
      if (days !== null && (days < 0 || days > 31)) return invalid('payslip_sharing.share_after_days', 'OUT_OF_RANGE');
      const group = find(params.groupId);
      if (!group) return error(404, 'NOT_FOUND');
      const own = groupSettingsOf(db, group.id);
      if (input.expected_version !== own.version) return error(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      const cutoff = input.cutoff_day === undefined ? own.cutoff_day : input.cutoff_day;
      if (cutoff !== null && (cutoff < 1 || cutoff > 31)) return invalid('cutoff_day', 'OUT_OF_RANGE');
      const open = liveRuns(db, group.id)[0];
      if (cutoff !== own.cutoff_day && open && open.status !== 'LOCKED' && open.status !== 'SKIPPED') return error(409, 'CONFLICT', [{ field: 'cutoff_day', code: 'GROUP_RUN_OPEN' }]);
      const next = { pay_day, cutoff_day: cutoff, attendance_source, payslip_sharing };
      if (JSON.stringify(next) !== JSON.stringify({ pay_day: own.pay_day, cutoff_day: own.cutoff_day, attendance_source: own.attendance_source, payslip_sharing: own.payslip_sharing })) Object.assign(own, next, { version: own.version + 1 });
      return HttpResponse.json(settingsView(db, group.id));
    }),
    http.get('*/v1/payroll/pay-groups/:groupId/settings/cutoff-preview', ({ params, request }) => {
      if (!store.readAllowed) return error(403, 'FORBIDDEN');
      const group = find(params.groupId);
      if (!group) return error(404, 'NOT_FOUND');
      const given = new URL(request.url).searchParams.get('day');
      const day = given === null ? null : Number(given);
      if (day !== null && !(day >= 1 && day <= 31)) return invalid('day', 'OUT_OF_RANGE');
      const latest = liveRuns(db, group.id)[0];
      return HttpResponse.json({ items: windowsFrom(db, group.id, latest ? shiftMonth(latest.month, 1) : monthOf(db.today), 3, day) });
    }),
    http.put('*/v1/payroll/pay-groups/:groupId/windows/:month', async ({ params, request }) => {
      const input = (await request.json()) as Schemas['PayGroupWindowInput'];
      if (!store.settingsAllowed) return error(403, 'FORBIDDEN');
      const group = find(params.groupId);
      if (!group) return error(404, 'NOT_FOUND');
      const month = String(params.month);
      if (input.to !== null && monthOf(input.to) !== month) return invalid('to', 'OUT_OF_RANGE');
      const own = groupSettingsOf(db, group.id);
      if (input.expected_version !== own.version) return error(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      const runs = liveRuns(db, group.id);
      if (runs.some((run) => run.month > month)) return error(409, 'CONFLICT', [{ field: 'month', code: 'LATER_MONTH_OPENED' }]);
      const run = runs.find((one) => one.month === month);
      if (run && run.status !== 'DRAFT' && run.status !== 'CALCULATED') return error(409, 'CONFLICT', [{ field: 'month', code: 'GROUP_RUN_SENT' }]);
      if (input.to === null) delete own.windows[month];
      else own.windows[month] = input.to;
      own.version += 1;
      if (run) Object.assign(run, { attendance_window: { ...windowOfRun(db, run), to: own.windows[month] ?? payDateIn(month, own.cutoff_day ?? 31)! }, needs_recalculation: run.calculated_at !== null });
      return HttpResponse.json(settingsView(db, group.id));
    }),
    http.get('*/v1/payroll/pay-groups/:groupId/members', ({ params, request }) => {
      const query = new URL(request.url).searchParams;
      const others = query.get('who') === 'OTHERS';
      if (others ? !store.manageAllowed : !store.readAllowed) return error(403, 'FORBIDDEN');
      if (query.has('month') && !isMonth(query.get('month')!)) return invalid('month', 'INVALID_FORMAT');
      const group = find(params.groupId);
      if (!group) return error(404, 'NOT_FOUND');
      const month = query.get('month') ?? nextMonth(db, group.id);
      const told = store.manageAllowed || store.filesAllowed;
      if (!told && month > nextMonth(db, group.id)) return invalid('month', 'OUT_OF_RANGE');
      const filter = filterBy(db, query);
      if ('refused' in filter) return filter.refused;
      const home = defaultGroupOf(db, group.legal_entity_id).id;
      const people = db.people.employees
        .filter((one) => one.legal_entity_id === group.legal_entity_id && (!one.end_date || one.end_date >= `${month}-01`) && (others || one.hire_date < `${shiftMonth(month, 1)}-01`))
        .filter((one) => (groupOfEmployee(db, one.id, group.legal_entity_id, month) === group.id) !== others)
        .filter(filter.found)
        .filter((one) => finds(query, [one.employee_code, one.full_name_ar, one.full_name_en]))
        .sort((a, b) => a.employee_code.localeCompare(b.employee_code));
      const page = pageOf(people, query, ({ id }) => id);
      if (!page) return invalid('cursor', 'INVALID_VALUE');
      const target = others ? group.id : home;
      const items = page.items.map((one): Schemas['PayGroupPerson'] => {
        const current = groupOfEmployee(db, one.id, group.legal_entity_id, month);
        const unit = db.people.orgUnits.find(({ id }) => id === one.org_unit_id);
        const moves = movesOf(db, one.id);
        const next = moves.find((row) => row.from_month > month);
        return {
          employee: refOf(one),
          org_unit_name_ar: unit?.name_ar ?? null,
          org_unit_name_en: unit?.name_en ?? null,
          pay_group_id: current,
          since_month: moves.findLast((row) => row.from_month <= month)?.from_month ?? null,
          next_move: next ? { pay_group_id: next.pay_group_id, from_month: next.from_month } : null,
          ...(!told || current === target ? { movable_from: null, not_movable: null } : others && !group.active ? { movable_from: null, not_movable: 'GROUP_OFF' as const } : movableFrom(db, one, month, current, target)),
        };
      });
      return HttpResponse.json({ month, total: people.length, items, page: page.page } satisfies Schemas['PayGroupPersonPage']);
    }),
    http.get('*/v1/payroll/pay-groups/:groupId/candidates', ({ params, request }) => {
      const query = new URL(request.url).searchParams;
      if (!store.readAllowed || (!store.mayApproval && store.assigns.length === 0)) return error(403, 'FORBIDDEN');
      if (!find(params.groupId)) return error(404, 'NOT_FOUND');
      const found = store
        .directory()
        .filter(({ status, employee }) => status === 'ACTIVE' && (employee ? finds(query, [employee.employee_code, employee.full_name_ar, employee.full_name_en]) : !query.get('q')))
        .sort((a, b) => Number(!a.employee) - Number(!b.employee) || (a.employee?.employee_code ?? a.membership_id).localeCompare(b.employee?.employee_code ?? b.membership_id));
      const page = pageOf(found, query, ({ membership_id: id }) => id);
      if (!page) return invalid('cursor', 'INVALID_VALUE');
      const items = page.items.map(({ membership_id, employee }): Schemas['PayGroupCandidate'] => ({ membership_id, employee: employee ?? null, active: true, can_decide: !store.cannotDecide.has(membership_id) }));
      return HttpResponse.json({ items, page: page.page } satisfies Schemas['PayGroupCandidatePage']);
    }),
  ];
}
