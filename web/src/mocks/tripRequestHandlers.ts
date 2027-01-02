import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type { Employee } from '@/modules/people/peopleTypes';
import { FIELD_OF, MAX_DAYS, amountStays, chosenOf, fits, paidOutside, typedAmount } from '@/modules/trips/tripModel';
import { TRIP_TYPE_CODE, type Trip, type TripAmountInput, type TripForm, type TripInput, type TripPage, type TripProblem, type TripTerms, type TripWorking } from '@/modules/trips/tripTypes';
import { type ApprovalsDb, MOCK_COLLEAGUE, MOCK_ME, MOCK_TYPE_DEFAULTS, assignMock, mockPersonOf, submitMockRequest } from './approvalsHandlers';
import { employeeId } from './peopleData';
import { type TripsMock, tripId } from './tripPolicyHandlers';

/**
 * The business trips API as the server answers it (T-0270, `payroll::trips`): cities and amounts come from the policies of
 * `tripPolicyHandlers`, and a waiting trip pays what today's policy gives (`trip_amount::working`) or what HR typed. Synthetic only.
 */
export interface TripRequestsDb {
  rows: Trip[];
  trips: TripsMock;
  employees: Employee[];
  approvals: ApprovalsDb;
  today: string;
  /** What the signed-in user may do; he is the first employee. */
  may: { readAll: boolean; request: boolean; forOthers: boolean; manage: boolean; amounts: boolean };
  /** The item "business trip" is off for everybody here (`trip_switch`). */
  stopped?: boolean;
  /** Why the run that carries a trip does not let it go. */
  held?: 'IN_PAYROLL' | 'BANK_FILE_EXPORTED';
}

export const createTripRequestsDb = (parts: Pick<TripRequestsDb, 'trips' | 'employees' | 'approvals' | 'today'>): TripRequestsDb => {
  const db: TripRequestsDb = { ...parts, rows: [], may: { readAll: true, request: true, forOthers: true, manage: true, amounts: true } };
  addTripRequestType(parts.approvals);
  const before = parts.approvals.lastApproval;
  parts.approvals.lastApproval = (request) => {
    if (request.request_type_code !== TRIP_TYPE_CODE) return before?.(request) ?? null;
    const row = db.rows.find(({ id }) => id === request.entity_ref);
    return row?.amount_change?.by_membership_id === MOCK_ME ? { field: 'member', code: 'CHANGED_THE_AMOUNT' } : null;
  };
  const seen = parts.approvals.amountOf;
  parts.approvals.amountOf = (request) => {
    if (request.request_type_code !== TRIP_TYPE_CODE) return seen?.(request);
    const row = db.rows.find(({ id }) => id === request.entity_ref);
    return row && payOf(db, row).amount;
  };
  return db;
};

const policyOf = (db: TripRequestsDb, employee: string) => db.trips.policies.find(({ employees }) => employees.includes(employee)) ?? null;
const destinationOf = (db: TripRequestsDb, place: ReturnType<typeof rawPlace> & object): TripTerms['destination'] => ({
  ...place,
  city_name: db.trips.cities.find(({ id }) => id === place.city_id)!.name,
  total: place.accommodation + place.transport + place.food,
});
const rawPlace = (db: TripRequestsDb, employee: string, city: string) => policyOf(db, employee)?.destinations.find(({ city_id }) => city_id === city);

/** What the policy of today says of a trip (`trip_amount::offer`). */
function offer(db: TripRequestsDb, trip: Trip): { terms: TripTerms | null; working: TripWorking | null; problem: TripProblem | null } {
  const policy = policyOf(db, trip.employee.id);
  if (!policy) return { terms: null, working: null, problem: 'NO_TRIP_POLICY' };
  const place = rawPlace(db, trip.employee.id, trip.city.id);
  if (!place) return { terms: null, working: null, problem: 'CITY_NOT_IN_POLICY' };
  const terms = { policy: { id: policy.id, name: policy.name }, stay_basis: policy.stay_basis, destination: destinationOf(db, place) };
  const counted_days = place.travel_days === 0 ? trip.calendar_days : Math.min(trip.calendar_days, place.travel_days);
  const parts = chosenOf(trip.allowances).map((allowance) => {
    const units = allowance === 'ACCOMMODATION' && policy.stay_basis === 'PER_NIGHT' ? counted_days - 1 : counted_days;
    const rate = place[FIELD_OF[allowance]];
    return { allowance, rate, units, amount: rate * units };
  });
  return { terms, working: { counted_days, parts, total: parts.reduce((sum, { amount }) => sum + amount, 0) }, problem: null };
}

/** With what HR typed in place of it. */
function payOf(db: TripRequestsDb, trip: Trip) {
  const now = offer(db, trip);
  const typed = typedAmount(trip);
  return { ...now, amount: typed ?? now.working?.total ?? null, problem: typed === null ? now.problem : null };
}

/** The decision of the request reaches the trip (the server's worker does it). */
function sync(db: TripRequestsDb) {
  for (const row of db.rows) {
    const approval = db.approvals.requests.find(({ id }) => id === row.approval_request_id);
    const status = approval?.status;
    if (row.status !== 'PENDING' || (status !== 'APPROVED' && status !== 'REJECTED' && status !== 'CANCELLED')) continue;
    Object.assign(row, { status, decided_at: approval?.decided_at ?? new Date().toISOString() });
    if (status === 'APPROVED') Object.assign(row, payOf(db, row));
  }
}

/** `single`: read by its number, a step of its approval chain sees the amounts without a right on runs. */
function shown(db: TripRequestsDb, row: Trip, single = false): Trip {
  const own = row.employee.id === employeeId(0);
  const decides = single && db.approvals.requests.some(({ id, assignee_membership_id }) => id === row.approval_request_id && assignee_membership_id === MOCK_ME);
  const amounts = own || db.may.amounts || decides;
  const now = row.status === 'PENDING' ? payOf(db, row) : row;
  return {
    ...row,
    problem: now.problem,
    amounts_shown: amounts,
    terms: amounts ? now.terms : null,
    working: amounts ? now.working : null,
    // While it waits: what it would pay if it were approved now.
    amount: amounts ? now.amount : null,
    amount_change: amounts ? row.amount_change : null,
    may_change_amount: !own && db.may.manage && db.may.amounts && (row.status === 'PENDING' || row.status === 'APPROVED'),
    payment: amounts ? row.payment : null,
    // Never said to himself: a settlement can be prepared before he knows.
    in_settlement: row.in_settlement && !own && db.may.amounts,
    may_withdraw: row.status === 'APPROVED' && (own ? db.may.request && row.first_day > db.today : db.may.manage),
  };
}

const refused = (status: 400 | 403 | 404 | 409, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code: status === 403 ? 'FORBIDDEN' : status === 404 ? 'NOT_FOUND' : status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', message: 'mock', request_id: 'mock', details } }, { status });

export function createTripRequestHandlers(db: TripRequestsDb): RequestHandler[] {
  const person = (id: string | null | undefined) => {
    const own = !id || id === employeeId(0);
    if (own ? !db.may.request : !db.may.forOthers) return null;
    return db.employees.find((one) => one.id === (id ?? employeeId(0))) ?? null;
  };
  return [
    http.get('*/v1/payroll/trips/form', ({ request }) => {
      const employee = person(new URL(request.url).searchParams.get('employee_id'));
      if (!employee) return refused(403);
      const policy = policyOf(db, employee.id);
      const sees = employee.id === employeeId(0) || db.may.amounts;
      return HttpResponse.json({
        employee: refOf(employee),
        stopped: db.stopped ?? false,
        policy: policy && { id: policy.id, name: policy.name },
        stay_basis: policy?.stay_basis ?? null,
        destinations: [
          ...(policy?.destinations ?? []).map((place) => {
            const destination = destinationOf(db, place);
            return { city: { id: place.city_id, name: destination.city_name }, in_policy: true, destination: sees ? destination : null };
          }),
          ...db.trips.cities.filter(({ id }) => !policy?.destinations.some(({ city_id }) => city_id === id)).map((city) => ({ city: { ...city }, in_policy: false, destination: null })),
        ],
      } satisfies TripForm);
    }),
    http.get('*/v1/payroll/trips', ({ request }) => {
      sync(db);
      const query = new URL(request.url).searchParams;
      const who = query.get('employee_id') ?? (db.may.readAll ? null : employeeId(0));
      const q = query.get('q')?.trim().toLowerCase();
      const found = db.rows
        .filter((row) => (!who || row.employee.id === who) && (!query.get('status') || row.status === query.get('status')))
        .filter((row) => query.get('needs_amount') !== 'true' || (row.status === 'APPROVED' && row.amount === null && !paidOutside(row)))
        .filter(({ employee }) => !q || [employee.full_name_ar, employee.full_name_en].some((name) => name.toLowerCase().includes(q)))
        .toSorted((a, b) => b.first_day.localeCompare(a.first_day) || b.id.localeCompare(a.id));
      const start = Number(query.get('cursor') ?? 0);
      const end = start + Number(query.get('limit') ?? 50);
      const more = end < found.length;
      return HttpResponse.json({
        items: found.slice(start, end).map((row) => shown(db, row)),
        total: found.length,
        page: { has_more: more, next_cursor: more ? String(end) : null },
        may_request: db.may.request,
        may_request_for_others: db.may.forOthers,
      } satisfies TripPage);
    }),
    http.get('*/v1/payroll/trips/:id', ({ params }) => {
      sync(db);
      const row = db.rows.find(({ id }) => id === params.id);
      return row ? HttpResponse.json(shown(db, row, true)) : refused(404);
    }),
    http.post('*/v1/payroll/trips', async ({ request }) => {
      sync(db);
      const input = (await request.json()) as TripInput;
      const wrong: Array<{ field: string; code: string }> = [];
      if (input.first_day > addDays(db.today, MAX_DAYS) || input.first_day < addDays(db.today, -MAX_DAYS)) wrong.push({ field: 'first_day', code: 'OUT_OF_RANGE' });
      if (input.last_day < input.first_day) wrong.push({ field: 'last_day', code: 'BEFORE_FIRST_DAY' });
      else if (input.last_day >= addDays(input.first_day, MAX_DAYS)) wrong.push({ field: 'last_day', code: 'TOO_LONG' });
      if (!fits(input.purpose)) wrong.push({ field: 'purpose', code: 'INVALID_LENGTH' });
      if (wrong.length > 0) return refused(400, wrong);
      const employee = person(input.employee_id);
      if (!employee) return refused(403);
      if (input.first_day < employee.hire_date) return refused(409, [{ field: 'first_day', code: 'NOT_EMPLOYED' }]);
      if (db.stopped) return refused(409, [{ field: 'employee_id', code: 'TRIPS_STOPPED' }]);
      if (!db.trips.cities.some(({ id }) => id === input.city_id)) return refused(400, [{ field: 'city_id', code: 'NOT_FOUND' }]);
      if (db.rows.some((row) => row.employee.id === employee.id && (row.status === 'PENDING' || row.status === 'APPROVED') && row.first_day <= input.last_day && row.last_day >= input.first_day))
        return refused(409, [{ field: 'first_day', code: 'TRIP_OVERLAPS' }]);
      return HttpResponse.json(shown(db, storeTrip(db, employee, input)), { status: 201 });
    }),
    http.put('*/v1/payroll/trips/:id/amount', async ({ request, params }) => {
      sync(db);
      const input = (await request.json()) as TripAmountInput;
      const amount = input.amount ?? null;
      const why = amount !== null || input.paid_outside_run;
      if (amount !== null && (amount < 0 || amount > 1_000_000_000)) return refused(400, [{ field: 'amount', code: 'OUT_OF_RANGE' }]);
      if (why && !fits(input.note ?? '')) return refused(400, [{ field: 'note', code: 'INVALID_LENGTH' }]);
      const row = db.rows.find(({ id }) => id === params.id);
      if (!row) return refused(404);
      if (!db.may.manage || !db.may.amounts) return refused(403);
      if (row.employee.id === employeeId(0)) return refused(403, [{ field: 'trip_id', code: 'OWN_RECORD' }]);
      if (row.status !== 'PENDING' && row.status !== 'APPROVED') return refused(409, [{ field: 'status', code: 'NOT_OPEN' }]);
      if (row.in_settlement) return refused(409, [{ field: 'status', code: 'IN_SETTLEMENT' }]);
      if (row.payment && db.held) return refused(409, [{ field: 'status', code: db.held }]);
      if (amountStays(row) && amount !== typedAmount(row)) return refused(409, [{ field: 'amount', code: 'ALREADY_APPROVED' }]);
      row.amount_change = why ? { amount, paid_outside_run: input.paid_outside_run, note: input.note!.trim(), at: new Date().toISOString(), by: mockPersonOf(MOCK_ME), by_membership_id: MOCK_ME } : null;
      if (row.status === 'APPROVED' && amount !== null) Object.assign(row, { amount, problem: null });
      if (input.paid_outside_run) row.payment = null;
      return HttpResponse.json(shown(db, row));
    }),
    http.post('*/v1/payroll/trips/:id/withdrawal', async ({ request, params }) => {
      sync(db);
      const { reason } = (await request.json()) as { reason: string };
      if (!fits(reason)) return refused(400, [{ field: 'reason', code: 'INVALID_LENGTH' }]);
      const row = db.rows.find(({ id }) => id === params.id);
      if (!row) return refused(404);
      const own = row.employee.id === employeeId(0);
      if (own ? !db.may.request : !db.may.manage) return refused(403);
      if (row.status === 'WITHDRAWN') return HttpResponse.json(shown(db, row));
      if (row.status !== 'APPROVED') return refused(409, [{ field: 'status', code: 'NOT_APPROVED' }]);
      if (own && row.first_day <= db.today) return refused(403, [{ field: 'trip_id', code: 'OWN_RECORD' }]);
      if (row.in_settlement) return own ? refused(403, [{ field: 'trip_id', code: 'OWN_RECORD' }]) : refused(409, [{ field: 'status', code: 'IN_SETTLEMENT' }]);
      if (row.payment && db.held) return refused(409, [{ field: 'status', code: db.held }]);
      Object.assign(row, { status: 'WITHDRAWN', payment: null, withdrawal: { at: new Date().toISOString(), by: mockPersonOf(MOCK_ME), by_membership_id: MOCK_ME, reason: reason.trim() } });
      return HttpResponse.json(shown(db, row));
    }),
  ];
}

const refOf = ({ id, employee_code, full_name_ar, full_name_en }: Employee): Trip['employee'] => ({ id, employee_code, full_name_ar, full_name_en });

/** Writes the trip and its approvals request, as one call of the server does. */
export function storeTrip(db: TripRequestsDb, employee: Employee, input: Omit<TripInput, 'employee_id'>, requester = MOCK_ME): Trip {
  const id = tripId(db.trips, 'd');
  const city = db.trips.cities.find((one) => one.id === input.city_id)!;
  const calendar_days = Math.round((Date.parse(input.last_day) - Date.parse(input.first_day)) / 86_400_000) + 1;
  const chosen = chosenOf(input.allowances);
  const facts = { city: city.name, first_day: input.first_day, last_day: input.last_day, days: calendar_days, ...(chosen.length > 0 ? { allowances: chosen.join(',') } : {}) };
  const now = new Date().toISOString();
  const approval = submitMockRequest(db.approvals, requester, { request_type_code: TRIP_TYPE_CODE, subject_ref: employee.id, entity_ref: id, facts: asApiObject(facts) }, now);
  approval.subject = refOf(employee);
  const row: Trip = {
    id,
    employee: refOf(employee),
    city: { ...city },
    first_day: input.first_day,
    last_day: input.last_day,
    calendar_days,
    purpose: input.purpose.trim(),
    allowances: input.allowances,
    status: 'PENDING',
    problem: null,
    amounts_shown: true,
    terms: null,
    working: null,
    amount: null,
    amount_change: null,
    may_change_amount: false,
    payment: null,
    in_settlement: false,
    may_withdraw: false,
    approval_request_id: approval.id,
    requested_by: mockPersonOf(requester),
    requested_by_membership_id: requester,
    decided_at: null,
    withdrawal: null,
    created_at: now,
  };
  db.rows.push(row);
  return row;
}

/** An approved one with what the approval froze: the amount is the test's own number, no rule. */
export function approveTrip(db: TripRequestsDb, row: Trip, amount: number, payment: Trip['payment'] = null) {
  const at = new Date().toISOString();
  Object.assign(row, { status: 'APPROVED', decided_at: at, ...offer(db, row), problem: null, amount, payment });
  const request = db.approvals.requests.find(({ id }) => id === row.approval_request_id);
  if (request) Object.assign(request, { status: 'APPROVED', decided_at: at, current_step: null, assignee: null, assignee_membership_id: null, step_due_at: null });
}

/** The built-in request type «رحلة عمل», with its default path. */
function addTripRequestType(approvals: ApprovalsDb) {
  if (approvals.types.some(({ code }) => code === TRIP_TYPE_CODE)) return;
  const at = '2026-12-01T07:00:00Z';
  const id = '10000000-0000-4000-8000-000000002700';
  approvals.types.push({ id, code: TRIP_TYPE_CODE, name_ar: 'رحلة عمل', name_en: 'Business trip', module: 'payroll', enabled: true, submit_mode: 'BOTH', created_at: at, updated_at: at, ...MOCK_TYPE_DEFAULTS });
  approvals.chains.push({
    id: '20000000-0000-4000-8000-000000002700',
    request_type_id: id,
    people: [],
    name: 'المدير المباشر',
    priority: 100,
    condition: null,
    steps: [{ actor: 'DIRECT_MANAGER', manager_level: 1, sla_days: 2, on_timeout: 'ESCALATE' }],
    active: true,
    version: 1,
    created_at: at,
    updated_at: at,
  });
}

/** Two cities and a policy for the first employees. */
export function seedTripPolicy(db: TripRequestsDb, people = 4) {
  const [riyadh, jeddah] = ['الرياض', 'جدة'].map((name) => ({ id: tripId(db.trips, 'c'), name })) as [{ id: string; name: string }, { id: string; name: string }];
  db.trips.cities.push(riyadh, jeddah);
  db.trips.policies.push({
    id: tripId(db.trips, 'd'),
    version: 1,
    name: 'رحلات داخل المملكة',
    stay_basis: 'PER_NIGHT',
    destinations: [
      { city_id: riyadh.id, travel_days: 0, accommodation: 45_000, transport: 15_000, food: 12_000 },
      { city_id: jeddah.id, travel_days: 5, accommodation: 50_000, transport: 0, food: 12_000 },
    ],
    employees: db.employees.slice(0, people).map(({ id }) => id),
  });
  return { riyadh, jeddah };
}

/** The demo company: one waits for my decision, one of mine waits, one is approved and in a run, one was cancelled. */
export function seedTrips(db: TripRequestsDb) {
  const { riyadh, jeddah } = seedTripPolicy(db);
  const [me, colleague, third, fourth] = db.employees as [Employee, Employee, Employee, Employee];
  const all = { accommodation: true, transport: true, food: true };
  const day = (n: number) => addDays(db.today, n);
  const waiting = storeTrip(db, colleague, { city_id: riyadh.id, first_day: day(6), last_day: day(8), purpose: 'زيارة عميل وتسليم المشروع', allowances: all }, MOCK_COLLEAGUE);
  const request = db.approvals.requests.find(({ id }) => id === waiting.approval_request_id);
  if (request) assignMock(request, MOCK_ME);
  storeTrip(db, me, { city_id: jeddah.id, first_day: day(12), last_day: day(13), purpose: 'معرض الموارد البشرية', allowances: { ...all, food: false } });
  const paid = storeTrip(db, third, { city_id: riyadh.id, first_day: day(-9), last_day: day(-7), purpose: 'تدريب فرع الرياض', allowances: all });
  approveTrip(db, paid, 120_000, { run_id: '90000000-0000-4000-8000-000000000001', month: db.today.slice(0, 7), way: 'OUTSIDE_RUN' });
  const abroad = { id: tripId(db.trips, 'c'), name: 'تبوك' };
  db.trips.cities.push(abroad);
  const bare = storeTrip(db, fourth, { city_id: abroad.id, first_day: day(-4), last_day: day(-3), purpose: 'افتتاح فرع تبوك', allowances: all });
  approveTrip(db, bare, 0);
  Object.assign(bare, { amount: null, problem: 'CITY_NOT_IN_POLICY' });
  const plain = storeTrip(db, me, { city_id: riyadh.id, first_day: day(20), last_day: day(20), purpose: 'اجتماع ربع سنوي', allowances: { accommodation: false, transport: false, food: false } });
  approveTrip(db, plain, 0);
  const cancelled = storeTrip(db, fourth, { city_id: jeddah.id, first_day: day(3), last_day: day(4), purpose: 'جرد مستودع جدة', allowances: all });
  approveTrip(db, cancelled, 62_000);
  Object.assign(cancelled, { status: 'WITHDRAWN', withdrawal: { at: new Date().toISOString(), by: mockPersonOf(MOCK_ME), by_membership_id: MOCK_ME, reason: 'تأجل الجرد إلى الشهر القادم' } });
}
