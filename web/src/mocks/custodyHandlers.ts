import { addDays, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Asset, AssetInput, AssetUpdate, Assignment, AssignmentInput, Clearance, ReturnInput } from '@/modules/custody/custodyTypes';
import { type PeopleDb, createPeopleDb } from './peopleData';

/**
 * MSW handlers for `/v1/custody/*` (T-0124 contract): asset catalog, assign (one OPEN per asset),
 * acknowledge (EMPLOYEE for oneself, SIGNED_FORM otherwise), return (LOST allowed → AVAILABLE),
 * clearance. Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

export interface CustodyDb {
  people: PeopleDb;
  assets: Asset[];
  assignments: Assignment[];
  /** The employee the signed-in user is (`/v1/leave/me`): acknowledging his own item = EMPLOYEE. */
  meEmployeeId: string;
  today: string;
  seq: number;
}

function addAsset(db: CustodyDb, input: AssetInput): Asset {
  const asset: Asset = {
    id: uuid('c0000000', ++db.seq),
    asset_code: input.asset_code,
    category: input.category,
    name: input.name,
    serial_number: input.serial_number ?? null,
    value: input.value ?? null,
    note: input.note ?? null,
    status: 'AVAILABLE',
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
    created_at: T0,
  };
  db.assignments.push(assignment);
  Object.assign(asset, { status: 'ASSIGNED', current_assignment_id: assignment.id, current_employee_id: input.employee_id, assigned_on: input.assigned_on });
  return assignment;
}

/** Seeds: 5 assets — a laptop with "me" (not acknowledged), a phone with "me" (signed form), a car with employee 2, a free card, a retired phone. */
export function createCustodyDb({
  people = createPeopleDb(),
  today = todayCivilDate(),
  withData = true,
}: { people?: PeopleDb; today?: string; withData?: boolean } = {}): CustodyDb {
  const db: CustodyDb = { people, assets: [], assignments: [], meEmployeeId: people.employees[0]?.id ?? '', today, seq: 0 };
  const [first, second] = people.employees;
  if (!withData || !first || !second) return db;
  const laptop = addAsset(db, { asset_code: 'IT-0001', category: 'LAPTOP', name: 'حاسب محمول 14 بوصة', serial_number: 'SN-TEST-0001', value: 450_000 });
  const phone = addAsset(db, { asset_code: 'IT-0002', category: 'PHONE', name: 'جوال عمل', serial_number: null, value: 250_000 });
  const car = addAsset(db, { asset_code: 'CAR-01', category: 'VEHICLE', name: 'سيارة خدمة', value: 6_000_000 });
  addAsset(db, { asset_code: 'AC-0007', category: 'ACCESS_CARD', name: 'بطاقة دخول المبنى', value: null });
  const old = addAsset(db, { asset_code: 'IT-0000', category: 'PHONE', name: 'جوال قديم', value: 50_000 });
  Object.assign(old, { status: 'RETIRED', retired_at: T0 });
  assign(db, laptop, { asset_id: laptop.id, employee_id: first.id, assigned_on: addDays(today, -40), condition: 'NEW', signed_form: false });
  assign(db, phone, { asset_id: phone.id, employee_id: first.id, assigned_on: addDays(today, -20), condition: 'GOOD', signed_form: true });
  assign(db, car, { asset_id: car.id, employee_id: second.id, assigned_on: addDays(today, -90), condition: 'GOOD', signed_form: true });
  return db;
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

export function createCustodyHandlers(db: CustodyDb): RequestHandler[] {
  const findAsset = (id: string) => db.assets.find((asset) => asset.id === id);
  const findAssignment = (id: string) => db.assignments.find((item) => item.id === id);
  return [
    http.get('*/v1/custody/assets', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const status = query.get('status');
      const category = query.get('category');
      const items = [...db.assets]
        .sort((a, b) => a.asset_code.localeCompare(b.asset_code))
        .filter((asset) => (!status || asset.status === status) && (!category || asset.category === category));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    }),
    http.post('*/v1/custody/assets', async ({ request }) => {
      const input = (await request.json()) as AssetInput;
      if (db.assets.some((asset) => asset.asset_code === input.asset_code)) return error(409, 'CONFLICT', [{ field: 'asset_code', code: 'DUPLICATE' }]);
      return HttpResponse.json(addAsset(db, input), { status: 201 });
    }),
    http.put('*/v1/custody/assets/:assetId', async ({ params, request }) => {
      const asset = findAsset(String(params.assetId));
      if (!asset) return error(404, 'NOT_FOUND');
      if (asset.status === 'RETIRED') return error(409, 'CONFLICT', [{ field: 'status', code: 'RETIRED' }]);
      const input = (await request.json()) as AssetUpdate;
      Object.assign(asset, { ...input, serial_number: input.serial_number ?? null, value: input.value ?? null, note: input.note ?? null });
      return HttpResponse.json(asset);
    }),
    http.post('*/v1/custody/assets/:assetId/retire', ({ params }) => {
      const asset = findAsset(String(params.assetId));
      if (!asset) return error(404, 'NOT_FOUND');
      if (asset.status === 'ASSIGNED') return error(409, 'CONFLICT', [{ field: 'status', code: 'ASSIGNED' }]);
      Object.assign(asset, { status: 'RETIRED', retired_at: T0 });
      return HttpResponse.json(asset);
    }),
    http.get('*/v1/custody/assignments', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const employee = query.get('employee_id');
      const assetId = query.get('asset_id');
      const status = query.get('status');
      const items = [...db.assignments]
        .reverse()
        .filter((item) => (!employee || item.employee_id === employee) && (!assetId || item.asset_id === assetId) && (!status || item.status === status));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    }),
    http.post('*/v1/custody/assignments', async ({ request }) => {
      const input = (await request.json()) as AssignmentInput;
      const asset = findAsset(input.asset_id);
      if (!asset) return error(404, 'NOT_FOUND');
      if (asset.status !== 'AVAILABLE') return error(409, 'CONFLICT', [{ field: 'asset_id', code: 'NOT_AVAILABLE' }]);
      if (input.assigned_on > db.today) return error(422, 'VALIDATION_FAILED', [{ field: 'assigned_on', code: 'IN_THE_FUTURE' }]);
      return HttpResponse.json(assign(db, asset, input), { status: 201 });
    }),
    http.get('*/v1/custody/assignments/:assignmentId', ({ params }) => {
      const item = findAssignment(String(params.assignmentId));
      return item ? HttpResponse.json(item) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/custody/assignments/:assignmentId/acknowledge', ({ params }) => {
      const item = findAssignment(String(params.assignmentId));
      if (!item) return error(404, 'NOT_FOUND');
      if (item.status !== 'OPEN') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_OPEN' }]);
      if (item.acknowledged) return error(409, 'CONFLICT', [{ field: 'acknowledged', code: 'ALREADY_ACKNOWLEDGED' }]);
      Object.assign(item, { acknowledged: true, acknowledged_at: T0, acknowledged_via: item.employee_id === db.meEmployeeId ? 'EMPLOYEE' : 'SIGNED_FORM' });
      return HttpResponse.json(item);
    }),
    http.post('*/v1/custody/assignments/:assignmentId/return', async ({ params, request }) => {
      const item = findAssignment(String(params.assignmentId));
      if (!item) return error(404, 'NOT_FOUND');
      if (item.status !== 'OPEN') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_OPEN' }]);
      const input = (await request.json()) as ReturnInput;
      if (input.returned_on < item.assigned_on) return error(422, 'VALIDATION_FAILED', [{ field: 'returned_on', code: 'BEFORE_ASSIGNED_ON' }]);
      Object.assign(item, { status: 'RETURNED', returned_on: input.returned_on, condition_in: input.condition, return_note: input.note ?? null });
      const asset = findAsset(item.asset_id);
      if (asset) Object.assign(asset, { status: 'AVAILABLE', current_assignment_id: null, current_employee_id: null, assigned_on: null });
      return HttpResponse.json(item);
    }),
    http.get('*/v1/custody/employees/:employeeId/clearance', ({ params }) => {
      const employeeId = String(params.employeeId);
      const outstanding = db.assignments
        .filter((item) => item.employee_id === employeeId && item.status === 'OPEN')
        .sort((a, b) => a.assigned_on.localeCompare(b.assigned_on));
      const body: Clearance = {
        employee_id: employeeId,
        cleared: outstanding.length === 0,
        outstanding,
        outstanding_value: outstanding.reduce((sum, item) => sum + (item.value ?? 0), 0),
      };
      return HttpResponse.json(body);
    }),
  ];
}
