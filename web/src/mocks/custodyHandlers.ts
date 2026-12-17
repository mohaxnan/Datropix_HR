import { addDays, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { ASSET_CATEGORIES } from '@/modules/custody/custodyTypes';
import { needsDamageCase } from '@/modules/custody/damageModel';
import type {
  Asset,
  AssetCategory,
  AssetInput,
  AssetState,
  AssetUpdate,
  Assignment,
  AssignmentInput,
  Clearance,
  CorrectionInput,
  CustodyRequest,
  CustodyRequestInput,
  CustodyStage,
  CustodySummary,
  CustodyType,
  CustodyTypeInput,
  CustodyTypeUpdate,
  CustodyUndertaking,
  DisputeInput,
  ReturnInput,
  TransferInput,
  UndertakingInput,
} from '@/modules/custody/custodyTypes';
import { type DamageStore, createDamageHandlers } from './custodyDamageMock';
import { type PeopleDb, createPeopleDb } from './peopleData';

/**
 * MSW handlers for `/v1/custody/*` (T-0124, lifecycle of T-0154 B2: `backend/crates/custody`), with the server's
 * refusals. An approval is not played: a request for an item stays PENDING until a test or the seed changes it.
 * Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;
/** An item is "to be given back" this many days before its expected day. */
const RETURN_DUE_DAYS = 7;

export interface CustodyDb {
  people: PeopleDb;
  types: CustodyType[];
  /** Every wording, the one in force last. */
  undertakings: CustodyUndertaking[];
  assets: Asset[];
  assignments: Assignment[];
  requests: CustodyRequest[];
  /** Damaged, lost and incomplete items (T-0154 B3). */
  damage: DamageStore;
  /** The employee the signed-in user is (`/v1/leave/me`): acknowledging his own item = EMPLOYEE. */
  meEmployeeId: string;
  today: string;
  seq: number;
}

const BUILT_IN_NAMES: Record<AssetCategory, [string, string, CustodyType['number_kind']]> = {
  LAPTOP: ['حاسب محمول', 'Laptop', 'SERIAL'],
  PHONE: ['جوال', 'Phone', 'IMEI'],
  VEHICLE: ['سيارة', 'Vehicle', 'PLATE'],
  ACCESS_CARD: ['بطاقة دخول', 'Access card', 'CARD_NUMBER'],
  SIM_CARD: ['شريحة اتصال', 'SIM card', 'CARD_NUMBER'],
  KEY: ['مفتاح', 'Key', 'NONE'],
  TOOL: ['عدة أو أداة', 'Tool', 'SERIAL'],
  UNIFORM: ['زي العمل', 'Uniform', 'NONE'],
  OTHER: ['أخرى', 'Other', 'SERIAL'],
};

function builtInTypes(): CustodyType[] {
  return ASSET_CATEGORIES.map((category, index) => ({
    id: uuid('c2000000', index + 1),
    category,
    name_ar: BUILT_IN_NAMES[category][0],
    name_en: BUILT_IN_NAMES[category][1],
    number_kind: BUILT_IN_NAMES[category][2],
    accessories: category === 'LAPTOP' ? ['شاحن', 'حقيبة'] : [],
    return_months: null,
    undertaking_required: category === 'LAPTOP' || category === 'VEHICLE',
    built_in: true,
    active: true,
    updated_at: T0,
  }));
}

const refOf = ({ id, name_ar, name_en, number_kind }: CustodyType) => ({ id, name_ar, name_en, number_kind });
const typeFor = (db: CustodyDb, category: AssetCategory, id?: string | null) =>
  db.types.find((type) => (id ? type.id === id : type.built_in && type.category === category));

/** `state` is exact; `status` reads maintenance and lost as RETIRED, as the server does. */
export function moveAsset(asset: Asset, state: AssetState): void {
  asset.state = state;
  asset.status = state === 'AVAILABLE' || state === 'ASSIGNED' ? state : 'RETIRED';
  if (state === 'ASSIGNED') return;
  Object.assign(asset, { current_assignment_id: null, current_employee_id: null, assigned_on: null });
}

function addAsset(db: CustodyDb, input: AssetInput): Asset {
  const type = typeFor(db, input.category, input.type_id);
  const asset: Asset = {
    id: uuid('c0000000', ++db.seq),
    asset_code: input.asset_code,
    category: input.category,
    custody_type: type ? refOf(type) : null,
    name: input.name,
    serial_number: input.serial_number ?? null,
    value: input.value ?? null,
    note: input.note ?? null,
    status: 'AVAILABLE',
    state: 'AVAILABLE',
    current_assignment_id: null,
    current_employee_id: null,
    assigned_on: null,
    retired_at: null,
    created_at: T0,
    updated_at: T0,
  };
  db.assets.push(asset);
  return asset;
}

function assign(db: CustodyDb, asset: Asset, input: AssignmentInput): Assignment {
  const assignment: Assignment = {
    id: uuid('c1000000', ++db.seq),
    asset_id: asset.id,
    asset_code: asset.asset_code,
    asset_name: asset.name,
    category: asset.category,
    custody_type: asset.custody_type,
    serial_number: asset.serial_number,
    value: asset.value,
    employee_id: input.employee_id,
    assigned_on: input.assigned_on,
    condition_out: input.condition,
    condition_in: null,
    returned_on: null,
    note: input.note ?? null,
    return_note: null,
    acknowledged: !!input.signed_form,
    acknowledged_via: input.signed_form ? 'SIGNED_FORM' : null,
    acknowledged_at: input.signed_form ? T0 : null,
    status: 'OPEN',
    expected_return_on: input.expected_return_on ?? null,
    accessories: input.accessories ?? [],
    accessories_missing: [],
    undertaking_id: null,
    request_id: input.request_id ?? null,
    dispute: null,
    created_at: T0,
  };
  db.assignments.push(assignment);
  moveAsset(asset, 'ASSIGNED');
  Object.assign(asset, { current_assignment_id: assignment.id, current_employee_id: input.employee_id, assigned_on: input.assigned_on });
  return assignment;
}

const isDisputed = (item: Assignment) => !!item.dispute && !item.dispute.resolved_at;
const returnAsked = (db: CustodyDb, item: Assignment) => db.requests.some((request) => request.assignment_id === item.id && request.status === 'APPROVED');

/** As the server derives it (`assignments.rs`, `CustodyStage`). */
function stage(db: CustodyDb, item: Assignment): CustodyStage {
  if (item.status !== 'OPEN') return item.status;
  if (isDisputed(item)) return 'DISPUTED';
  if (!item.acknowledged) return 'AWAITING_RECEIPT';
  const due = item.expected_return_on && item.expected_return_on <= addDays(db.today, RETURN_DUE_DAYS);
  return due || returnAsked(db, item) ? 'RETURN_DUE' : 'HELD';
}

function shown(db: CustodyDb, item: Assignment): Assignment {
  const type = typeFor(db, item.category, item.custody_type?.id);
  const damage = db.damage.cases.find((candidate) => candidate.assignment_id === item.id);
  return {
    ...item,
    damage_case: damage ? { id: damage.id, status: damage.status } : null,
    stage: stage(db, item),
    overdue: item.status === 'OPEN' && !!item.expected_return_on && item.expected_return_on < db.today,
    undertaking_required: type?.undertaking_required ?? false,
  };
}

function addRequest(db: CustodyDb, employeeId: string, input: CustodyRequestInput, status: CustodyRequest['status']): CustodyRequest {
  const item = db.assignments.find((candidate) => candidate.id === input.assignment_id);
  const type = db.types.find((candidate) => candidate.id === input.type_id);
  const request: CustodyRequest = {
    id: uuid('c3000000', ++db.seq),
    employee_id: employeeId,
    kind: input.kind,
    custody_type: type ? refOf(type) : (item?.custody_type ?? null),
    assignment_id: item?.id ?? null,
    asset_code: item?.asset_code ?? null,
    asset_name: item?.asset_name ?? null,
    wanted_on: input.wanted_on,
    expected_return_on: input.expected_return_on ?? null,
    reason: input.reason ?? null,
    status,
    approval_request_id: null,
    decided_at: status === 'PENDING' ? null : T0,
    created_at: T0,
  };
  db.requests.push(request);
  return request;
}

/**
 * Seeds: 5 assets: a laptop with "me" (not acknowledged), a phone with "me" (signed form), a car with employee 2, a
 * free card, a retired phone. `withRequests`: an approved request for a laptop of employee 3, and one to collect.
 */
export function createCustodyDb({
  people = createPeopleDb(),
  today = todayCivilDate(),
  withData = true,
  withRequests = false,
}: { people?: PeopleDb; today?: string; withData?: boolean; withRequests?: boolean } = {}): CustodyDb {
  const db: CustodyDb = {
    people,
    types: builtInTypes(),
    undertakings: [
      {
        id: uuid('c4000000', 1),
        version: 1,
        text_ar: 'أتعهّد بالمحافظة على العهدة واستخدامها لأغراض العمل، وإعادتها عند الطلب أو عند انتهاء الخدمة.',
        text_en: 'I undertake to look after this item, use it for work, and return it on request or at the end of service.',
        created_at: T0,
      },
    ],
    assets: [],
    assignments: [],
    requests: [],
    damage: { cases: [], decidedByMe: new Set() },
    meEmployeeId: people.employees[0]?.id ?? '',
    today,
    seq: 0,
  };
  const [first, second, third] = people.employees;
  if (!withData || !first || !second) return db;
  const laptop = addAsset(db, { asset_code: 'IT-0001', category: 'LAPTOP', name: 'حاسب محمول 14 بوصة', serial_number: 'SN-TEST-0001', value: 450_000 });
  const phone = addAsset(db, { asset_code: 'IT-0002', category: 'PHONE', name: 'جوال عمل', serial_number: null, value: 250_000 });
  const car = addAsset(db, { asset_code: 'CAR-01', category: 'VEHICLE', name: 'سيارة خدمة', value: 6_000_000 });
  addAsset(db, { asset_code: 'AC-0007', category: 'ACCESS_CARD', name: 'بطاقة دخول المبنى', value: null });
  const old = addAsset(db, { asset_code: 'IT-0000', category: 'PHONE', name: 'جوال قديم', value: 50_000 });
  moveAsset(old, 'RETIRED');
  old.retired_at = T0;
  assign(db, laptop, { asset_id: laptop.id, employee_id: first.id, assigned_on: addDays(today, -40), condition: 'NEW', signed_form: false, accessories: ['شاحن', 'حقيبة'] });
  assign(db, phone, { asset_id: phone.id, employee_id: first.id, assigned_on: addDays(today, -20), condition: 'GOOD', signed_form: true });
  assign(db, car, { asset_id: car.id, employee_id: second.id, assigned_on: addDays(today, -90), condition: 'GOOD', signed_form: true, accessories: ['مفتاح احتياطي'] });
  if (withRequests && third) {
    addAsset(db, { asset_code: 'IT-0003', category: 'LAPTOP', name: 'حاسب محمول 13 بوصة', serial_number: 'SN-TEST-0003', value: 380_000 });
    const type = typeFor(db, 'LAPTOP')!;
    addRequest(db, third.id, { kind: 'ISSUE', type_id: type.id, wanted_on: addDays(today, 3), reason: 'أعمل من مقر العميل هذا الشهر' }, 'APPROVED');
    addRequest(db, second.id, { kind: 'RETURN', assignment_id: db.assignments[2]!.id, wanted_on: addDays(today, 1) }, 'APPROVED');
    addRequest(db, first.id, { kind: 'ISSUE', type_id: typeFor(db, 'ACCESS_CARD')!.id, wanted_on: addDays(today, 2) }, 'PENDING');
  }
  return db;
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}
const conflict = (field: string, code: string) => error(409, 'CONFLICT', [{ field, code }]);
const invalid = (field: string, code: string) => error(400, 'VALIDATION_FAILED', [{ field, code }]);
const page = <T>(items: T[]) => HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
const pdf = () => new HttpResponse('%PDF-1.7 synthetic', { headers: { 'Content-Type': 'application/pdf' } });

export function createCustodyHandlers(db: CustodyDb): RequestHandler[] {
  const findAsset = (id: unknown) => db.assets.find((asset) => asset.id === id);
  const findAssignment = (id: unknown) => db.assignments.find((item) => item.id === id);
  const undertaking = () => db.undertakings.at(-1)!;
  const answer = (item: Assignment, status = 200) => HttpResponse.json(shown(db, item), { status });
  /** Somebody else's OPEN item, or why not. */
  const managed = (id: unknown): Assignment | ReturnType<typeof error> => {
    const item = findAssignment(id);
    if (!item) return error(404, 'NOT_FOUND');
    if (item.employee_id === db.meEmployeeId) return invalid('employee_id', 'OWN_CUSTODY');
    return item.status === 'OPEN' ? item : conflict('status', 'NOT_OPEN');
  };
  const refused = (found: Assignment | ReturnType<typeof error>): found is ReturnType<typeof error> => found instanceof Response;
  /** The receipt can be confirmed or disputed. */
  const receiptClosed = (item: Assignment) => {
    if (item.status !== 'OPEN') return conflict('status', 'NOT_OPEN');
    if (item.acknowledged) return conflict('acknowledged', 'ALREADY_ACKNOWLEDGED');
    return isDisputed(item) ? conflict('status', 'DISPUTED') : null;
  };
  const closeReturns = (item: Assignment, status: CustodyRequest['status']) => {
    for (const request of db.requests) if (request.assignment_id === item.id && request.status === 'APPROVED') request.status = status;
  };

  return [
    ...createDamageHandlers(db),
    http.get('*/v1/custody/types', () => HttpResponse.json({ items: [...db.types].sort((a, b) => Number(b.active) - Number(a.active)) })),
    http.post('*/v1/custody/types', async ({ request }) => {
      const input = (await request.json()) as CustodyTypeInput;
      if (db.types.some((type) => type.name_ar === input.name_ar)) return conflict('name_ar', 'DUPLICATE');
      const type: CustodyType = {
        accessories: [],
        undertaking_required: false,
        ...input,
        return_months: input.return_months ?? null,
        id: uuid('c2000000', 100 + ++db.seq),
        built_in: false,
        active: true,
        updated_at: T0,
      };
      db.types.push(type);
      return HttpResponse.json(type, { status: 201 });
    }),
    http.put('*/v1/custody/types/:typeId', async ({ params, request }) => {
      const type = db.types.find((candidate) => candidate.id === params.typeId);
      if (!type) return error(404, 'NOT_FOUND');
      const input = (await request.json()) as CustodyTypeUpdate;
      if (db.types.some((other) => other !== type && other.name_ar === input.name_ar)) return conflict('name_ar', 'DUPLICATE');
      Object.assign(type, input, { return_months: input.return_months ?? null });
      for (const asset of db.assets) if (asset.custody_type?.id === type.id) asset.custody_type = refOf(type);
      return HttpResponse.json(type);
    }),
    http.put('*/v1/custody/undertaking', async ({ request }) => {
      const version = undertaking().version + 1;
      db.undertakings.push({ ...((await request.json()) as UndertakingInput), id: uuid('c4000000', version), version, created_at: T0 });
      return HttpResponse.json(undertaking());
    }),
    http.get('*/v1/custody/undertaking', () => HttpResponse.json(undertaking())),
    http.get('*/v1/custody/undertakings', () => HttpResponse.json({ items: [...db.undertakings].reverse() })),
    http.get('*/v1/custody/undertakings/:undertakingId', ({ params }) => {
      const found = db.undertakings.find((version) => version.id === params.undertakingId);
      return found ? HttpResponse.json(found) : error(404, 'NOT_FOUND');
    }),
    http.get('*/v1/custody/summary', () => {
      const open = db.assignments.filter((item) => item.status === 'OPEN').map((item) => shown(db, item));
      const waiting = (kind: CustodyRequest['kind']) => db.requests.filter((request) => request.kind === kind && request.status === 'APPROVED').length;
      const body: CustodySummary = {
        open: open.length,
        awaiting_receipt: open.filter((item) => item.stage === 'AWAITING_RECEIPT').length,
        disputed: open.filter((item) => item.stage === 'DISPUTED').length,
        overdue: open.filter((item) => item.overdue).length,
        requests_to_hand_over: waiting('ISSUE'),
        requests_to_collect: waiting('RETURN'),
        damage_undecided: db.damage.cases.filter((item) => item.status === 'OPEN').length,
        charges_not_told: db.damage.cases.filter((item) => item.status === 'CHARGED' && !item.told_on).length,
        returns_without_case: db.assignments.filter((item) => needsDamageCase(shown(db, item))).length,
        objections_open: db.damage.cases.filter((item) => item.status === 'CHARGED' && item.objection?.status === 'SUBMITTED').length,
      };
      return HttpResponse.json(body);
    }),
    http.get('*/v1/custody/assets', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const [state, typeId, category, text] = ['state', 'type_id', 'category', 'q'].map((key) => query.get(key)) as Array<string | null>;
      const items = [...db.assets]
        .sort((a, b) => a.asset_code.localeCompare(b.asset_code))
        .filter(
          (asset) =>
            (!state || asset.state === state) &&
            (!typeId || asset.custody_type?.id === typeId) &&
            (!category || asset.category === category) &&
            (!text || [asset.asset_code, asset.serial_number ?? '', asset.name].some((value) => value.toLowerCase().includes(text.toLowerCase()))),
        );
      return page(items);
    }),
    http.post('*/v1/custody/assets', async ({ request }) => {
      const input = (await request.json()) as AssetInput;
      if (db.assets.some((asset) => asset.asset_code === input.asset_code)) return conflict('asset_code', 'DUPLICATE');
      return HttpResponse.json(addAsset(db, input), { status: 201 });
    }),
    http.put('*/v1/custody/assets/:assetId', async ({ params, request }) => {
      const asset = findAsset(params.assetId);
      if (!asset) return error(404, 'NOT_FOUND');
      if (asset.state === 'RETIRED') return conflict('status', 'RETIRED');
      const { type_id, ...input } = (await request.json()) as AssetUpdate;
      const keeps = !type_id && input.category === asset.category;
      const type = keeps ? null : typeFor(db, input.category, type_id);
      Object.assign(asset, input, { serial_number: input.serial_number ?? null, value: input.value ?? null, note: input.note ?? null });
      if (type) asset.custody_type = refOf(type);
      return HttpResponse.json(asset);
    }),
    http.post('*/v1/custody/assets/:assetId/retire', ({ params }) => {
      const asset = findAsset(params.assetId);
      if (!asset) return error(404, 'NOT_FOUND');
      if (asset.state === 'ASSIGNED' || asset.state === 'RETIRED') return conflict('status', asset.state);
      moveAsset(asset, 'RETIRED');
      asset.retired_at = T0;
      return HttpResponse.json(asset);
    }),
    http.post('*/v1/custody/assets/:assetId/maintenance', async ({ params, request }) => {
      const asset = findAsset(params.assetId);
      if (!asset) return error(404, 'NOT_FOUND');
      const { in_maintenance } = (await request.json()) as { in_maintenance: boolean };
      if (in_maintenance && asset.state !== 'AVAILABLE') return conflict('state', 'NOT_AVAILABLE');
      if (!in_maintenance && asset.state !== 'MAINTENANCE' && asset.state !== 'LOST') return conflict('state', 'NOT_IN_MAINTENANCE');
      moveAsset(asset, in_maintenance ? 'MAINTENANCE' : 'AVAILABLE');
      return HttpResponse.json(asset);
    }),
    http.get('*/v1/custody/assets/:assetId', ({ params }) => {
      const asset = findAsset(params.assetId);
      return asset ? HttpResponse.json(asset) : error(404, 'NOT_FOUND');
    }),
    http.get('*/v1/custody/assignments', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const is = (key: string, value: string | undefined) => !query.get(key) || query.get(key) === value;
      const before = query.get('expected_before');
      const items = [...db.assignments]
        .reverse()
        .map((item) => shown(db, item))
        .filter(
          (item) =>
            is('employee_id', item.employee_id) &&
            is('asset_id', item.asset_id) &&
            is('status', item.status) &&
            is('stage', item.stage) &&
            is('type_id', item.custody_type?.id) &&
            (query.get('without_case') !== 'true' || needsDamageCase(item)) &&
            (!before || (item.status === 'OPEN' && !!item.expected_return_on && item.expected_return_on <= before)),
        );
      return page(items);
    }),
    http.post('*/v1/custody/assignments', async ({ request }) => {
      const input = (await request.json()) as AssignmentInput;
      const asset = findAsset(input.asset_id);
      if (!asset) return error(404, 'NOT_FOUND');
      if (asset.state !== 'AVAILABLE') return conflict('asset_id', 'NOT_AVAILABLE');
      if (input.assigned_on > db.today) return invalid('assigned_on', 'IN_THE_FUTURE');
      if (input.request_id) {
        const asked = db.requests.find((candidate) => candidate.id === input.request_id);
        if (asked?.status !== 'APPROVED' || asked.kind !== 'ISSUE' || asked.employee_id !== input.employee_id) return conflict('request_id', 'NOT_APPROVED');
        asked.status = 'COMPLETED';
      }
      return answer(assign(db, asset, input), 201);
    }),
    http.get('*/v1/custody/assignments/:assignmentId', ({ params }) => {
      const item = findAssignment(params.assignmentId);
      return item ? answer(item) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/custody/assignments/:assignmentId/acknowledge', async ({ params, request }) => {
      const item = findAssignment(params.assignmentId);
      if (!item) return error(404, 'NOT_FOUND');
      const closed = receiptClosed(item);
      if (closed) return closed;
      const accepted = ((await request.json().catch(() => null)) as { undertaking_id?: string | null } | null)?.undertaking_id ?? null;
      const own = item.employee_id === db.meEmployeeId;
      if (own && !accepted && shown(db, item).undertaking_required) return invalid('undertaking_id', 'REQUIRED');
      if (accepted && accepted !== undertaking().id) return conflict('undertaking_id', 'STALE');
      Object.assign(item, { acknowledged: true, acknowledged_at: T0, acknowledged_via: own ? 'EMPLOYEE' : 'SIGNED_FORM', undertaking_id: accepted });
      return answer(item);
    }),
    http.post('*/v1/custody/assignments/:assignmentId/dispute', async ({ params, request }) => {
      const item = findAssignment(params.assignmentId);
      if (!item) return error(404, 'NOT_FOUND');
      if (item.employee_id !== db.meEmployeeId) return error(403, 'FORBIDDEN');
      const closed = receiptClosed(item);
      if (closed) return closed;
      const input = (await request.json()) as DisputeInput;
      item.dispute = { reason: input.reason, note: input.note ?? null, disputed_at: T0, resolved_at: null };
      return answer(item);
    }),
    http.post('*/v1/custody/assignments/:assignmentId/correct', async ({ params, request }) => {
      const item = managed(params.assignmentId);
      if (refused(item)) return item;
      if (!isDisputed(item)) return conflict('status', 'NOT_DISPUTED');
      const input = (await request.json()) as CorrectionInput;
      Object.assign(item, { condition_out: input.condition, accessories: input.accessories, dispute: { ...item.dispute!, resolved_at: T0 } });
      return answer(item);
    }),
    http.post('*/v1/custody/assignments/:assignmentId/cancel', ({ params }) => {
      const item = managed(params.assignmentId);
      if (refused(item)) return item;
      if (!isDisputed(item)) return conflict('status', 'NOT_DISPUTED');
      Object.assign(item, { status: 'CANCELLED', dispute: { ...item.dispute!, resolved_at: T0 } });
      moveAsset(findAsset(item.asset_id)!, 'AVAILABLE');
      const asked = db.requests.find((candidate) => candidate.id === item.request_id);
      if (asked?.status === 'COMPLETED') asked.status = 'APPROVED';
      closeReturns(item, 'CANCELLED');
      return answer(item);
    }),
    http.post('*/v1/custody/assignments/:assignmentId/expected-return', async ({ params, request }) => {
      const item = managed(params.assignmentId);
      if (refused(item)) return item;
      const day = ((await request.json()) as { expected_return_on?: string | null }).expected_return_on ?? null;
      if (day && day < db.today) return invalid('expected_return_on', 'IN_THE_PAST');
      item.expected_return_on = day;
      return answer(item);
    }),
    http.post('*/v1/custody/assignments/:assignmentId/transfer', async ({ params, request }) => {
      const item = managed(params.assignmentId);
      if (refused(item)) return item;
      const input = (await request.json()) as TransferInput;
      if (input.condition === 'DAMAGED' || input.condition === 'LOST') return invalid('condition', 'RETURN_INSTEAD');
      if (input.to_employee_id === item.employee_id) return invalid('to_employee_id', 'SAME_EMPLOYEE');
      if (input.transferred_on < item.assigned_on) return invalid('transferred_on', 'BEFORE_ASSIGNED_ON');
      const missing = input.accessories_missing ?? [];
      Object.assign(item, { status: 'RETURNED', returned_on: input.transferred_on, condition_in: input.condition, accessories_missing: missing, return_note: input.note ?? null });
      closeReturns(item, 'COMPLETED');
      const opened = assign(db, findAsset(item.asset_id)!, {
        asset_id: item.asset_id,
        employee_id: input.to_employee_id,
        assigned_on: input.transferred_on,
        condition: input.condition,
        accessories: (item.accessories ?? []).filter((name) => !missing.includes(name)),
        expected_return_on: input.expected_return_on,
        note: input.note,
      });
      return HttpResponse.json({ returned: shown(db, item), opened: shown(db, opened) });
    }),
    http.post('*/v1/custody/assignments/:assignmentId/return', async ({ params, request }) => {
      const item = managed(params.assignmentId);
      if (refused(item)) return item;
      const input = (await request.json()) as ReturnInput;
      if (input.returned_on < item.assigned_on) return invalid('returned_on', 'BEFORE_ASSIGNED_ON');
      const missing = input.accessories_missing ?? [];
      if (missing.some((name) => !item.accessories?.includes(name))) return invalid('accessories_missing', 'NOT_HANDED_OVER');
      Object.assign(item, { status: 'RETURNED', returned_on: input.returned_on, condition_in: input.condition, accessories_missing: missing, return_note: input.note ?? null });
      closeReturns(item, 'COMPLETED');
      moveAsset(findAsset(item.asset_id)!, input.condition === 'LOST' ? 'LOST' : input.condition === 'DAMAGED' ? 'MAINTENANCE' : 'AVAILABLE');
      return answer(item);
    }),
    http.get('*/v1/custody/assignments/:assignmentId/receipt/pdf', ({ params, request }) => {
      const item = findAssignment(params.assignmentId);
      if (!item) return error(404, 'NOT_FOUND');
      const at = stage(db, item);
      if (new URL(request.url).searchParams.get('kind') === 'RETURN') {
        if (at !== 'RETURNED') return conflict('status', 'NOT_RETURNED');
        return item.condition_in === 'LOST' ? conflict('status', 'LOST') : pdf();
      }
      return at === 'DISPUTED' || at === 'CANCELLED' ? conflict('status', at) : pdf();
    }),
    http.get('*/v1/custody/employees/:employeeId/clearance/pdf', ({ params }) => {
      const his = (item: { employee_id: string }) => item.employee_id === params.employeeId;
      if (db.assignments.some((item) => his(item) && item.status === 'OPEN')) return conflict('outstanding', 'CUSTODY_OUTSTANDING');
      const open = db.damage.cases.some((item) => his(item) && (item.status === 'OPEN' || item.status === 'CHARGED'));
      return open ? conflict('outstanding', 'DAMAGE_CASE_OPEN') : pdf();
    }),
    http.get('*/v1/custody/employees/:employeeId/clearance', ({ params }) => {
      const employeeId = String(params.employeeId);
      const outstanding = db.assignments
        .filter((item) => item.employee_id === employeeId && item.status === 'OPEN')
        .sort((a, b) => a.assigned_on.localeCompare(b.assigned_on))
        .map((item) => shown(db, item));
      const body: Clearance = {
        employee_id: employeeId,
        cleared: outstanding.length === 0,
        outstanding,
        outstanding_value: outstanding.reduce((sum, item) => sum + (item.value ?? 0), 0),
      };
      return HttpResponse.json(body);
    }),
    http.get('*/v1/custody/requests', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const is = (key: string, value: string) => !query.get(key) || query.get(key) === value;
      return page([...db.requests].reverse().filter((item) => is('employee_id', item.employee_id) && is('kind', item.kind) && is('status', item.status)));
    }),
    http.post('*/v1/custody/requests', async ({ request }) => {
      if (!db.meEmployeeId) return invalid('employee_id', 'NOT_LINKED');
      const input = (await request.json()) as CustodyRequestInput;
      if (input.wanted_on < db.today) return invalid('wanted_on', 'IN_THE_PAST');
      if (input.kind === 'ISSUE') {
        const type = db.types.find((candidate) => candidate.id === input.type_id);
        if (!type?.active) return invalid('type_id', type ? 'ARCHIVED' : 'UNKNOWN');
        return HttpResponse.json(addRequest(db, db.meEmployeeId, input, 'PENDING'), { status: 201 });
      }
      const item = findAssignment(input.assignment_id);
      if (!item || item.employee_id !== db.meEmployeeId) return error(404, 'NOT_FOUND');
      if (item.status !== 'OPEN') return conflict('status', 'NOT_OPEN');
      if (returnAsked(db, item)) return conflict('assignment_id', 'ALREADY_REQUESTED');
      return HttpResponse.json(addRequest(db, db.meEmployeeId, input, 'APPROVED'), { status: 201 });
    }),
    http.get('*/v1/custody/requests/:requestId', ({ params }) => {
      const found = db.requests.find((request) => request.id === params.requestId);
      return found ? HttpResponse.json(found) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/custody/requests/:requestId/cancel', async ({ params, request }) => {
      const found = db.requests.find((request) => request.id === params.requestId);
      if (!found) return error(404, 'NOT_FOUND');
      if (found.status !== 'APPROVED') return conflict('status', 'NOT_WAITING');
      const reason = ((await request.json().catch(() => null)) as { reason?: string | null } | null)?.reason ?? null;
      if (reason && found.employee_id === db.meEmployeeId) return invalid('reason', 'NOT_ALLOWED');
      Object.assign(found, { status: 'CANCELLED', close_reason: reason });
      return HttpResponse.json(found);
    }),
  ];
}
