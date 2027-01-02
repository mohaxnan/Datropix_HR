import { addDays, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Employee } from '@/modules/people/peopleTypes';
import {
  EXCUSE_KINDS,
  type ExcuseRules,
  LEGAL_MINIMUM_BP,
  MAX_MULTIPLIER_BP,
  RATE_BP,
  type OvertimePolicyProblem,
  type OvertimeRequestPolicy,
  type OvertimeRules,
  type TimePolicy,
  type TimePolicyConflicts,
  type TimePolicyInput,
  type TimePolicyKind,
  UNSAVED_POLICY_ID,
} from '@/modules/time/policies/policyModel';
import type { AttendanceDay } from '@/modules/time/timeTypes';

/**
 * The T-0237 attendance policies API as the server answers it (same paths, shapes and refusals as the contract):
 * ordered policies per kind, the default one written on the first read, the first covering policy wins. The
 * overtime request and correction mocks ask `overtimePolicyCheck` / `correctionPolicyCheck`. Synthetic only.
 */

export interface PoliciesDb {
  items: TimePolicy[];
  seq: number;
  /** PUNCH_LOCATION (T-0242): set by the punch places mock — own-policy holders and known location groups. */
  punchLocation?: { holders: (policyId: string) => number; groupExists: (groupId: string) => boolean };
  /**
   * Employee groups as targets (T-0237 slice 2), set by whoever knows the people mock: the members of a group today
   * (undefined = no such group), and the groups that read personal data this reader may not see.
   */
  groups?: { members: (groupId: string) => readonly string[] | undefined; hidden?: ReadonlySet<string> };
}

export const createPoliciesDb = (): PoliciesDb => ({ items: [], seq: 0 });

/** What the server writes as a kind's default: everybody, the behaviour before policies. */
export const DEFAULT_OVERTIME: OvertimeRules = {
  money: { enabled: true, rate: 'NORMAL', multiplier_bp: RATE_BP.NORMAL },
  time_off_enabled: false,
  limits: null,
  conditions: { two_punches: false, full_shift: false },
};

class Refusal extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: Array<{ field: string; code: string }>;
  constructor(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
    super(code);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}
const invalid = (field: string, code: string) => new Refusal(400, 'VALIDATION_FAILED', [{ field, code }]);
const conflict = (field: string, code: string) => new Refusal(409, 'CONFLICT', [{ field, code }]);

async function guard(run: () => Response | Promise<Response>): Promise<Response> {
  try {
    return await run();
  } catch (error) {
    if (!(error instanceof Refusal)) throw error;
    const { status, code, details } = error;
    return HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
  }
}

const uuid = (n: number) => `8c000000-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;
const AT = '2026-12-01T07:00:00Z';

function rulesOf(kind: TimePolicyKind): Pick<TimePolicy, 'overtime' | 'excuse' | 'punch_correction' | 'punch_location'> {
  return {
    // T-0242: the seeded location policy is closed (nobody punches himself), phone channel only.
    punch_location: kind === 'PUNCH_LOCATION' ? { mode: 'BLOCKED', channels: ['MOBILE'], location_group_id: null } : null,
    overtime: kind === 'OVERTIME' ? structuredClone(DEFAULT_OVERTIME) : null,
    excuse:
      kind === 'EXCUSE'
        ? { kinds: [...EXCUSE_KINDS], reasons: 'PERSONAL_AND_WORK', personal: null, work: null, whole_lateness_over_grace: false }
        : null,
    punch_correction: kind === 'PUNCH_CORRECTION' ? { monthly_requests: null, submit_within_days: null } : null,
  };
}

/** A policy row as a test or the demo wants it (written at the bottom of its kind). */
export function addPolicy(db: PoliciesDb, kind: TimePolicyKind, patch: Partial<TimePolicy> = {}): TimePolicy {
  db.seq += 1;
  const policy: TimePolicy = {
    id: uuid(db.seq),
    kind,
    name: 'السياسة الافتراضية',
    position: db.items.filter((item) => item.kind === kind).length + 1,
    applies_to_all: true,
    org_unit_ids: [],
    employee_ids: [],
    group_ids: [],
    ...rulesOf(kind),
    // The first location policy is the company default (exactly one per company).
    is_default: kind === 'PUNCH_LOCATION' && !db.items.some((item) => item.kind === kind),
    employee_count: 0,
    employee_count_hidden: false,
    version: 1,
    created_at: AT,
    updated_at: AT,
    ...patch,
  };
  db.items.push(policy);
  return policy;
}

const ofKind = (db: PoliciesDb, kind: TimePolicyKind) => db.items.filter((item) => item.kind === kind).sort((a, b) => a.position - b.position);

function ensureDefault(db: PoliciesDb, kind: TimePolicyKind) {
  if (ofKind(db, kind).length === 0) addPolicy(db, kind);
}

/** The policy names him: by his org unit, by a group he is in today, or as an employee (not "everybody"). */
const names = (db: PoliciesDb, policy: TimePolicy, employee: Employee) =>
  policy.employee_ids.includes(employee.id) ||
  (employee.org_unit_id ? policy.org_unit_ids.includes(employee.org_unit_id) : false) ||
  (policy.group_ids ?? []).some((id) => db.groups?.members(id)?.includes(employee.id) ?? false);

const covers = (db: PoliciesDb, policy: TimePolicy, employee: Employee) => policy.applies_to_all || names(db, policy, employee);

/** The winning policy; `undefined` = the kind has no rows (the built-in default applies), null = none covers him. */
export function winner(db: PoliciesDb, kind: TimePolicyKind, employee: Employee): TimePolicy | null | undefined {
  const list = ofKind(db, kind);
  if (list.length === 0) return undefined;
  return list.find((policy) => covers(db, policy, employee)) ?? null;
}

/** A policy of the list names a group that reads personal data the reader may not see: nobody is counted or listed. */
const hides = (db: PoliciesDb, list: readonly TimePolicy[]) => list.some((policy) => (policy.group_ids ?? []).some((id) => db.groups?.hidden?.has(id) ?? false));

function counted(db: PoliciesDb, employees: readonly Employee[], kind: TimePolicyKind): TimePolicy[] {
  const list = ofKind(db, kind);
  const hidden = hides(db, list);
  for (const policy of list) {
    policy.employee_count = 0;
    policy.employee_count_hidden = hidden;
  }
  if (hidden) return list;
  for (const employee of employees) {
    if (employee.status !== 'ACTIVE') continue;
    const won = winner(db, kind, employee);
    if (won) won.employee_count += 1;
  }
  return list;
}

/**
 * The active employees more than one policy of `list` (in position order) names: the highest one that covers him
 * applies, the others that name him do not. A policy for everybody is only ever the winner.
 */
export function conflictsOf(db: PoliciesDb, employees: readonly Employee[], list: readonly TimePolicy[]): TimePolicyConflicts {
  if (hides(db, list)) return { count: 0, items: [], hidden: true };
  const items: TimePolicyConflicts['items'] = [];
  for (const employee of [...employees].sort((a, b) => a.id.localeCompare(b.id))) {
    if (employee.status !== 'ACTIVE') continue;
    const won = list.find((policy) => covers(db, policy, employee));
    const others = list.filter((policy) => policy.id !== won?.id && names(db, policy, employee));
    if (won && others.length > 0) items.push({ employee_id: employee.id, winner_policy_id: won.id, other_policy_ids: others.map((policy) => policy.id) });
  }
  return { count: items.length, items: items.slice(0, 200), hidden: false };
}

function check(db: PoliciesDb, body: TimePolicyInput, employees: readonly Employee[], self?: TimePolicy) {
  const name = body.name.trim();
  if (name.length < 1 || name.length > 100) throw invalid('name', 'INVALID_LENGTH');
  const units = body.org_unit_ids ?? [];
  const people = body.employee_ids ?? [];
  const groups = body.group_ids ?? [];
  if (body.applies_to_all && (units.length > 0 || people.length > 0 || groups.length > 0)) throw invalid('applies_to_all', 'TARGETS_WITH_ALL');
  if (!body.applies_to_all && units.length === 0 && people.length === 0 && groups.length === 0) throw invalid('applies_to_all', 'NO_TARGETS');
  if (groups.some((id) => db.groups?.members(id) === undefined)) throw invalid('group_ids', 'UNKNOWN_ID');
  if (groups.some((id) => db.groups?.hidden?.has(id))) throw new Refusal(403, 'FORBIDDEN');
  if (people.some((id) => !employees.some((employee) => employee.id === id))) throw invalid('employee_ids', 'UNKNOWN_ID');
  const own = { OVERTIME: 'overtime', EXCUSE: 'excuse', PUNCH_CORRECTION: 'punch_correction', PUNCH_LOCATION: 'punch_location' } as const;
  if (!body[own[body.kind]]) throw invalid(own[body.kind], 'REQUIRED');
  for (const field of Object.values(own)) if (field !== own[body.kind] && body[field]) throw invalid(field, 'NOT_FOR_KIND');
  if (body.kind !== 'PUNCH_LOCATION' && body.is_default != null) throw invalid('is_default', 'NOT_FOR_KIND');
  const location = body.punch_location;
  if (location) {
    const blocked = location.mode === 'BLOCKED';
    if (new Set(location.channels).size !== location.channels.length || (!blocked && location.channels.length === 0)) {
      throw invalid('punch_location.channels', 'INVALID_VALUE');
    }
    if (location.mode === 'LOCATION_GROUP' && !location.location_group_id) throw invalid('punch_location.location_group_id', 'REQUIRED');
    if (location.mode !== 'LOCATION_GROUP' && location.location_group_id) throw invalid('punch_location.location_group_id', 'NOT_FOR_MODE');
    if (location.location_group_id && !(db.punchLocation?.groupExists(location.location_group_id) ?? false)) {
      throw invalid('punch_location.location_group_id', 'UNKNOWN_ID');
    }
  }
  const overtime = body.overtime;
  if (overtime) {
    if (!overtime.money.enabled && !overtime.time_off_enabled) throw invalid('overtime', 'NO_COMPENSATION');
    if (overtime.money.rate === 'CUSTOM') {
      const bp = overtime.money.multiplier_bp;
      if (bp === null) throw invalid('overtime.money.multiplier_bp', 'REQUIRED');
      if (bp < LEGAL_MINIMUM_BP) throw invalid('overtime.money.multiplier_bp', 'BELOW_LEGAL_MINIMUM');
      if (bp > MAX_MULTIPLIER_BP) throw invalid('overtime.money.multiplier_bp', 'TOO_HIGH');
    } else if (overtime.money.multiplier_bp !== null && overtime.money.multiplier_bp !== RATE_BP[overtime.money.rate]) {
      throw invalid('overtime.money.multiplier_bp', 'NOT_THE_RATE');
    }
    const limits = overtime.limits;
    if (limits && limits.daily_minutes === null && limits.weekly_minutes === null && limits.monthly_minutes === null) {
      throw invalid('overtime.limits', 'AT_LEAST_ONE');
    }
  }
  if (body.excuse) {
    if (body.excuse.reasons === 'WORK_ONLY' && body.excuse.personal) throw invalid('excuse.personal', 'REASON_NOT_ALLOWED');
    if (body.excuse.reasons === 'PERSONAL_ONLY' && body.excuse.work) throw invalid('excuse.work', 'REASON_NOT_ALLOWED');
  }
  if (ofKind(db, body.kind).some((other) => other.id !== self?.id && other.name === name)) throw conflict('name', 'NAME_TAKEN');
}

/** The start day of the whole lateness as the server stores it (attendance `ExcuseRules::dated`). */
function dated(asked: ExcuseRules, before: ExcuseRules | null): ExcuseRules {
  // What is sent as the earlier times is not read.
  const rules: ExcuseRules = { ...asked };
  delete rules.whole_lateness_from;
  delete rules.whole_lateness_before;
  const today = todayCivilDate();
  const was = before?.whole_lateness_over_grace ? before.whole_lateness_from : null;
  const earlier = before?.whole_lateness_before ?? [];
  const from = rules.whole_lateness_over_grace ? (asked.whole_lateness_from ?? was ?? today) : null;
  const periods = from
    ? earlier.filter((one) => one.from < from).map((one) => ({ from: one.from, to: one.to < from ? one.to : addDays(from, -1) }))
    : [...earlier, ...(was && was < today ? [{ from: was, to: addDays(today, -1) }] : [])];
  return { ...rules, ...(from ? { whole_lateness_from: from } : {}), ...(periods.length > 0 ? { whole_lateness_before: periods } : {}) };
}

function store(target: TimePolicy, body: TimePolicyInput) {
  const money = body.overtime?.money;
  Object.assign(target, {
    name: body.name.trim(),
    applies_to_all: body.applies_to_all,
    org_unit_ids: body.applies_to_all ? [] : (body.org_unit_ids ?? []),
    employee_ids: body.applies_to_all ? [] : (body.employee_ids ?? []),
    group_ids: body.applies_to_all ? [] : (body.group_ids ?? []),
    overtime: body.overtime && money ? { ...body.overtime, money: { ...money, multiplier_bp: money.rate === 'CUSTOM' ? money.multiplier_bp : RATE_BP[money.rate] } } : null,
    excuse: body.excuse ? dated(body.excuse, target.excuse) : null,
    punch_correction: body.punch_correction ?? null,
    punch_location: body.punch_location ?? null,
    updated_at: new Date().toISOString(),
  });
}

/** Marking one location policy as the default clears the mark on the one before. */
function markDefault(db: PoliciesDb, policy: TimePolicy) {
  for (const other of ofKind(db, policy.kind)) {
    if (other.is_default && other.id !== policy.id) {
      other.is_default = false;
      other.version += 1;
    }
  }
  policy.is_default = true;
}

/**
 * Whether a save puts a new policy directly above the last one of its list instead of below it (backend
 * `policies::manage::goes_above_last`): only above a last policy that covers everybody, and then a policy that names
 * people (it applies to them at once) or any location policy. Any other new policy goes to the bottom.
 */
const aboveLast = (saved: readonly TimePolicy[], body: Pick<TimePolicyInput, 'kind' | 'applies_to_all'>): boolean =>
  saved.at(-1)?.applies_to_all === true && (!body.applies_to_all || body.kind === 'PUNCH_LOCATION');

/** Joins the policies mock to the people mock's employee groups: who a group holds today. */
export function linkPolicyGroups(db: PoliciesDb, members: (groupId: string) => readonly string[] | undefined) {
  db.groups = { ...db.groups, members };
}

export function createTimePoliciesHandlers(db: PoliciesDb, employees: () => readonly Employee[]): RequestHandler[] {
  const find = (id: unknown) => {
    const found = db.items.find((item) => item.id === id);
    if (!found) throw new Refusal(404, 'NOT_FOUND');
    return found;
  };
  const list = (kind: TimePolicyKind) => {
    const items = counted(db, employees(), kind);
    return HttpResponse.json({ items, conflicts: conflictsOf(db, employees(), items) });
  };
  return [
    http.get('*/v1/time/policies/effective', ({ request }) =>
      guard(() => {
        const id = new URL(request.url).searchParams.get('employee_id');
        const employee = employees().find((candidate) => candidate.id === id);
        if (!employee) throw new Refusal(404, 'NOT_FOUND');
        const effective = (kind: TimePolicyKind, rules: (policy: TimePolicy | null) => unknown) => {
          const won = winner(db, kind, employee);
          if (won === null) return null;
          return { policy_id: won?.id ?? null, name: won?.name ?? null, rules: rules(won ?? null) };
        };
        return HttpResponse.json({
          employee_id: employee.id,
          overtime: effective('OVERTIME', (policy) => policy?.overtime ?? DEFAULT_OVERTIME),
          excuse: effective('EXCUSE', (policy) => policy?.excuse ?? rulesOf('EXCUSE').excuse),
          punch_correction: effective('PUNCH_CORRECTION', (policy) => policy?.punch_correction ?? rulesOf('PUNCH_CORRECTION').punch_correction),
        });
      }),
    ),
    http.get('*/v1/time/policies', ({ request }) =>
      guard(() => {
        const kind = new URL(request.url).searchParams.get('kind') as TimePolicyKind;
        ensureDefault(db, kind);
        return list(kind);
      }),
    ),
    http.post('*/v1/time/policies/order', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as { kind: TimePolicyKind; policy_ids: string[] };
        const current = ofKind(db, body.kind).map((item) => item.id);
        const same = current.length === body.policy_ids.length && new Set(body.policy_ids).size === current.length && current.every((id) => body.policy_ids.includes(id));
        if (!same) throw invalid('policy_ids', 'NOT_THE_SAME_SET');
        body.policy_ids.forEach((id, index) => {
          const policy = find(id);
          if (policy.position !== index + 1) {
            policy.position = index + 1;
            policy.version += 1;
          }
        });
        return list(body.kind);
      }),
    ),
    http.post('*/v1/time/policies/conflicts', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as TimePolicyInput;
        const id = new URL(request.url).searchParams.get('policy_id');
        const self = id ? find(id) : undefined;
        ensureDefault(db, body.kind);
        if (self && body.kind !== self.kind) throw invalid('kind', 'KIND_FIXED');
        check(db, body, employees(), self);
        // The policy as it would be saved: in its own place when changed, where a new one goes (nil id) when new.
        const saved = ofKind(db, body.kind);
        // Hidden by the groups of the SAVED policies, as on the list, also when the change takes such a group away.
        if (hides(db, saved)) return HttpResponse.json(conflictsOf(db, employees(), saved));
        const draft: TimePolicy = { ...(self ?? { ...saved[0]!, id: UNSAVED_POLICY_ID, is_default: false }) };
        store(draft, body);
        const at = saved.length - (aboveLast(saved, body) ? 1 : 0);
        const drafted = self ? saved.map((policy) => (policy.id === self.id ? draft : policy)) : [...saved.slice(0, at), draft, ...saved.slice(at)];
        return HttpResponse.json(conflictsOf(db, employees(), drafted));
      }),
    ),
    http.post('*/v1/time/policies', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as TimePolicyInput;
        ensureDefault(db, body.kind);
        check(db, body, employees());
        const last = ofKind(db, body.kind).at(-1);
        const above = aboveLast(ofKind(db, body.kind), body);
        const created = addPolicy(db, body.kind);
        store(created, body);
        if (above && last) {
          created.position = last.position;
          last.position += 1;
          last.version += 1;
        }
        if (body.is_default === true) markDefault(db, created);
        counted(db, employees(), body.kind);
        return HttpResponse.json(created, { status: 201 });
      }),
    ),
    http.get('*/v1/time/policies/:id', ({ params }) => guard(() => HttpResponse.json(find(params.id)))),
    http.put('*/v1/time/policies/:id', ({ request, params }) =>
      guard(async () => {
        const target = find(params.id);
        const body = (await request.json()) as TimePolicyInput;
        if (body.expected_version === null || body.expected_version === undefined) throw invalid('expected_version', 'REQUIRED');
        if (body.kind !== target.kind) throw invalid('kind', 'KIND_FIXED');
        check(db, body, employees(), target);
        if (body.expected_version !== target.version) throw conflict('expected_version', 'STALE_VERSION');
        if (target.is_default && body.is_default === false) throw conflict('is_default', 'DEFAULT_REQUIRED');
        store(target, body);
        if (body.is_default === true && !target.is_default) markDefault(db, target);
        target.version += 1;
        counted(db, employees(), target.kind);
        return HttpResponse.json(target);
      }),
    ),
    http.delete('*/v1/time/policies/:id', ({ request, params }) =>
      guard(() => {
        const target = find(params.id);
        if (Number(new URL(request.url).searchParams.get('expected_version')) !== target.version) throw conflict('expected_version', 'STALE_VERSION');
        if (ofKind(db, target.kind).length === 1) throw conflict('id', 'LAST_POLICY');
        if (target.is_default) throw conflict('id', 'IS_DEFAULT');
        if (target.kind === 'PUNCH_LOCATION' && (db.punchLocation?.holders(target.id) ?? 0) > 0) throw conflict('id', 'IN_USE');
        db.items = db.items.filter((item) => item.id !== target.id);
        ofKind(db, target.kind).forEach((item, index) => (item.position = index + 1));
        return new HttpResponse(null, { status: 204 });
      }),
    ),
  ];
}

/** Minutes asked for on a day that wait or are approved (the overtime mock answers). */
export type AskedMinutes = (from: string, to: string) => number;

/**
 * The overtime policy's answer on a request, as the server checks it after the day's own problems: no policy,
 * conditions on the day, then the limits (daily, weekly from Sunday, calendar month).
 */
export function overtimePolicyCheck(
  db: PoliciesDb,
  employee: Employee,
  { date, minutes, today, day, asked }: { date: string; minutes: number | null; today: string; day: AttendanceDay | null; asked: AskedMinutes },
): { problem: OvertimePolicyProblem | null; policy: OvertimeRequestPolicy | null } {
  const won = winner(db, 'OVERTIME', employee);
  if (won === null) return { problem: 'NO_POLICY', policy: null };
  const rules = won?.overtime ?? DEFAULT_OVERTIME;
  const weekStart = (() => {
    const at = new Date(`${date}T00:00:00Z`);
    at.setUTCDate(at.getUTCDate() - at.getUTCDay());
    return at.toISOString().slice(0, 10);
  })();
  const weekEnd = new Date(Date.parse(`${weekStart}T00:00:00Z`) + 6 * 86_400_000).toISOString().slice(0, 10);
  const month = date.slice(0, 7);
  const used = { daily_minutes: asked(date, date), weekly_minutes: asked(weekStart, weekEnd), monthly_minutes: asked(`${month}-01`, `${month}-31`) };
  const remaining = rules.limits
    ? (['daily_minutes', 'weekly_minutes', 'monthly_minutes'] as const).reduce<number | null>((least, period) => {
        const limit = rules.limits?.[period];
        if (limit === null || limit === undefined) return least;
        const left = Math.max(0, limit - used[period]);
        return least === null ? left : Math.min(least, left);
      }, null)
    : null;
  const policy: OvertimeRequestPolicy = {
    policy_id: won?.id ?? null,
    name: won?.name ?? null,
    multiplier_bp: rules.money.multiplier_bp ?? RATE_BP.NORMAL,
    remaining_minutes: remaining,
  };
  const { two_punches, full_shift } = rules.conditions;
  let problem: OvertimePolicyProblem | null = null;
  if ((two_punches || full_shift) && date >= today) problem = 'DAY_NOT_OVER';
  else if (two_punches && (!day?.check_in || !day.check_out)) problem = 'TWO_PUNCHES_MISSING';
  else if (full_shift && (day?.status !== 'PRESENT' || day.late_minutes > 0 || day.early_leave_minutes > 0)) problem = 'SHIFT_NOT_COMPLETE';
  else if (minutes !== null && rules.limits) {
    const over = (period: 'daily_minutes' | 'weekly_minutes' | 'monthly_minutes') => {
      const limit = rules.limits?.[period];
      return limit !== null && limit !== undefined && used[period] + minutes > limit;
    };
    if (over('daily_minutes')) problem = 'OVER_DAILY_LIMIT';
    else if (over('weekly_minutes')) problem = 'OVER_WEEKLY_LIMIT';
    else if (over('monthly_minutes')) problem = 'OVER_MONTHLY_LIMIT';
  }
  return { problem, policy };
}

/** The punch-correction policy's refusal of a new request, or null (`requests` = waiting + approved of that month). */
export function correctionPolicyCheck(
  db: PoliciesDb,
  employee: Employee,
  { workDate, today, requests }: { workDate: string; today: string; requests: number },
): { status: number; field: string; code: string } | null {
  const rules = winner(db, 'PUNCH_CORRECTION', employee)?.punch_correction;
  if (!rules) return null;
  const days = Math.round((Date.parse(`${today}T00:00:00Z`) - Date.parse(`${workDate}T00:00:00Z`)) / 86_400_000);
  if (rules.submit_within_days !== null && days > rules.submit_within_days) return { status: 400, field: 'work_date', code: 'OUTSIDE_WINDOW' };
  if (rules.monthly_requests !== null && requests >= rules.monthly_requests) return { status: 409, field: 'work_date', code: 'MONTHLY_CAP' };
  return null;
}
