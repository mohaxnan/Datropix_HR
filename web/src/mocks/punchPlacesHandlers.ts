import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Employee } from '@/modules/people/peopleTypes';
import type { TimePolicy } from '@/modules/time/policies/policyModel';
import type { JobDb } from './jobChangeHandlers';
import type { PoliciesDb } from './timePoliciesHandlers';

type PunchLocationGroup = Schemas['PunchLocationGroup'];
type PunchLocationGroupInput = Schemas['PunchLocationGroupInput'];
type WorkLocationFenceInput = Schemas['WorkLocationFenceInput'];
type EffectivePunchPolicy = Schemas['EffectivePunchPolicy'];
type AllowedPunchLocation = Schemas['AllowedPunchLocation'];
type PunchSide = Schemas['PunchSide'];
type PunchPosition = Schemas['PunchPosition'];
type EmployeeDevice = Schemas['EmployeeDevice'];
type Device = Schemas['Device'];
type DeviceBindingMode = Schemas['DeviceBindingMode'];

/**
 * The T-0242 S1 punch places API as the server answers it (same paths, shapes and refusals as the contract): fences on
 * work locations, location groups, per-employee location policies and the effective policy. SYNTHETIC data only.
 */
export interface PunchPlacesDb {
  groups: PunchLocationGroup[];
  /** Employee id → his own location policy. */
  overrides: Map<string, { policy_id: string; version: number }>;
  /** Punch id → its kept coordinates (T-0242 S2); a punch not here answers 404 (none kept, deleted or out of reach). */
  positions: Map<string, PunchPosition>;
  /** Punch ids whose position was read, in order: proves a read happens only on demand. */
  positionReads: string[];
  /** Employee id → his phones as HR sees them, newest first (T-0242 S3). */
  devices: Map<string, EmployeeDevice[]>;
  /** The company's `time.device_binding.mode` as the devices list reports it. */
  bindingMode: DeviceBindingMode;
  seq: number;
}

export const createPunchPlacesDb = (): PunchPlacesDb => ({
  groups: [],
  overrides: new Map(),
  positions: new Map(),
  positionReads: [],
  devices: new Map(),
  bindingMode: 'OFF',
  seq: 0,
});

/** A phone row as a test or the demo wants it (no key, no hash: the server never answers them). */
export function addDevice(db: PunchPlacesDb, employeeId: string, patch: Partial<Device> = {}, releaseReason: string | null = null): EmployeeDevice {
  db.seq += 1;
  const device: Device = {
    id: uuid(0x900 + db.seq),
    status: 'ACTIVE',
    origin: 'FIRST_BIND',
    platform: 'IOS',
    label: 'iPhone 15',
    requested_at: AT,
    bound_at: AT,
    last_seen_on: '2026-12-20',
    ended_at: null,
    approval_request_id: null,
    ...patch,
  };
  const row: EmployeeDevice = { device, release_reason: releaseReason };
  db.devices.set(employeeId, [row, ...(db.devices.get(employeeId) ?? [])]);
  return row;
}

const AT = '2026-12-01T07:00:00Z';
const uuid = (n: number) => `8d000000-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;

type Detail = { field: string; code: string };
const failure = (status: number, code: string, details: Detail[] = []) =>
  HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
const invalid = (field: string, code: string) => failure(400, 'VALIDATION_FAILED', [{ field, code }]);
const conflict = (field: string, code: string) => failure(409, 'CONFLICT', [{ field, code }]);
const notFound = () => failure(404, 'NOT_FOUND');

/** A group row as a test or the demo wants it. */
export function addGroup(db: PunchPlacesDb, patch: Partial<PunchLocationGroup> = {}): PunchLocationGroup {
  db.seq += 1;
  const group: PunchLocationGroup = {
    id: uuid(db.seq),
    name_ar: `مجموعة ${db.seq}`,
    name_en: `Group ${db.seq}`,
    separate_in_out: false,
    location_ids: [],
    check_in_location_ids: [],
    check_out_location_ids: [],
    policy_count: 0,
    version: 1,
    created_at: AT,
    updated_at: AT,
    ...patch,
  };
  db.groups.push(group);
  return group;
}

/** "24.7136" → "24.713600"; null when it is not a number in range. */
function degrees(text: string, limit: number): string | null {
  if (!/^-?\d{1,3}(\.\d+)?$/.test(text.trim())) return null;
  const value = Number(text);
  return Number.isFinite(value) && Math.abs(value) <= limit ? value.toFixed(6) : null;
}

export function createPunchPlacesHandlers({
  db,
  job,
  policies,
  employees,
}: {
  db: PunchPlacesDb;
  job: JobDb;
  policies: PoliciesDb;
  employees: () => readonly Employee[];
}): RequestHandler[] {
  policies.punchLocation = {
    holders: (policyId) => [...db.overrides.values()].filter((own) => own.policy_id === policyId).length,
    groupExists: (groupId) => db.groups.some((group) => group.id === groupId),
  };
  const locationPolicies = () => policies.items.filter((item) => item.kind === 'PUNCH_LOCATION').sort((a, b) => a.position - b.position);
  const withCounts = (group: PunchLocationGroup): PunchLocationGroup => ({
    ...group,
    policy_count: locationPolicies().filter((policy) => policy.punch_location?.location_group_id === group.id).length,
  });

  function checkGroup(body: PunchLocationGroupInput, self?: PunchLocationGroup): Response | null {
    for (const field of ['name_ar', 'name_en'] as const) {
      const name = body[field].trim();
      if (name.length < 1 || name.length > 100) return invalid(field, 'INVALID_LENGTH');
      if (db.groups.some((other) => other.id !== self?.id && other[field] === name)) return conflict(field, 'NAME_TAKEN');
    }
    const lists = body.separate_in_out ? (['check_in_location_ids', 'check_out_location_ids'] as const) : (['location_ids'] as const);
    const hidden = body.separate_in_out ? (['location_ids'] as const) : (['check_in_location_ids', 'check_out_location_ids'] as const);
    for (const field of hidden) if ((body[field] ?? []).length > 0) return invalid(field, 'NOT_ALLOWED');
    for (const field of lists) {
      const ids = body[field] ?? [];
      if (ids.length === 0) return invalid(field, 'REQUIRED');
      if (ids.length > 500) return invalid(field, 'TOO_MANY');
      if (ids.some((id) => !job.locations.some((location) => location.id === id))) return invalid(field, 'UNKNOWN_ID');
    }
    return null;
  }

  function storeGroup(group: PunchLocationGroup, body: PunchLocationGroupInput) {
    Object.assign(group, {
      name_ar: body.name_ar.trim(),
      name_en: body.name_en.trim(),
      separate_in_out: body.separate_in_out,
      location_ids: body.separate_in_out ? [] : [...(body.location_ids ?? [])],
      check_in_location_ids: body.separate_in_out ? [...(body.check_in_location_ids ?? [])] : [],
      check_out_location_ids: body.separate_in_out ? [...(body.check_out_location_ids ?? [])] : [],
      updated_at: new Date().toISOString(),
    });
  }

  const covers = (policy: TimePolicy, employee: Employee) =>
    policy.applies_to_all || policy.employee_ids.includes(employee.id) || (employee.org_unit_id ? policy.org_unit_ids.includes(employee.org_unit_id) : false);

  function effective(employee: Employee): EffectivePunchPolicy {
    const list = locationPolicies();
    const own = db.overrides.get(employee.id);
    const pinned = own ? list.find((policy) => policy.id === own.policy_id) : undefined;
    const ordered = list.find((policy) => covers(policy, employee));
    const fallback = list.find((policy) => policy.is_default);
    const [policy, source] = pinned
      ? [pinned, 'OVERRIDE' as const]
      : ordered
        ? [ordered, 'ORDER' as const]
        : fallback
          ? [fallback, 'DEFAULT' as const]
          : [undefined, 'BUILT_IN' as const];
    const rules = policy?.punch_location ?? { mode: 'BLOCKED' as const, channels: ['MOBILE' as const], location_group_id: null };
    const fenced = job.locations.filter((location) => location.status === 'ACTIVE' && location.fence);
    const allowed = (id: string, side: PunchSide): AllowedPunchLocation[] => {
      const location = fenced.find((candidate) => candidate.id === id);
      return location?.fence
        ? [{ id: location.id, name_ar: location.name_ar, name_en: location.name_en, side, latitude: location.fence.latitude, longitude: location.fence.longitude, radius_m: location.fence.radius_m }]
        : [];
    };
    let locations: AllowedPunchLocation[] = [];
    let noPlaceToday = false;
    if (rules.mode === 'ANY_COMPANY_LOCATION' || rules.mode === 'ANYWHERE') locations = fenced.flatMap((location) => allowed(location.id, 'BOTH'));
    if (rules.mode === 'SCHEDULE') {
      const place = job.places.get(employee.id) ?? null;
      noPlaceToday = place === null;
      locations = place ? allowed(place, 'BOTH') : [];
    }
    if (rules.mode === 'LOCATION_GROUP') {
      const group = db.groups.find((candidate) => candidate.id === rules.location_group_id);
      locations = group
        ? group.separate_in_out
          ? [...group.check_in_location_ids.flatMap((id) => allowed(id, 'IN')), ...group.check_out_location_ids.flatMap((id) => allowed(id, 'OUT'))]
          : group.location_ids.flatMap((id) => allowed(id, 'BOTH'))
        : [];
    }
    return {
      employee_id: employee.id,
      policy: policy ? { id: policy.id, name: policy.name } : null,
      source,
      mode: rules.mode,
      channels: rules.channels,
      location_group_id: rules.location_group_id,
      locations,
      no_place_today: noPlaceToday,
      override_version: own?.version ?? null,
    };
  }

  const employee = (id: unknown) => employees().find((candidate) => candidate.id === id);

  return [
    http.put('*/v1/people/work-locations/:location/fence', async ({ params, request }) => {
      const location = job.locations.find((candidate) => candidate.id === params.location);
      if (!location) return notFound();
      const body = (await request.json()) as WorkLocationFenceInput;
      const latitude = degrees(body.latitude, 90);
      if (latitude === null) return invalid('latitude', 'INVALID_VALUE');
      const longitude = degrees(body.longitude, 180);
      if (longitude === null) return invalid('longitude', 'INVALID_VALUE');
      if (!Number.isInteger(body.radius_m) || body.radius_m < 50 || body.radius_m > 5000) return invalid('radius_m', 'OUT_OF_RANGE');
      if (body.expected_version !== location.version) return conflict('expected_version', 'STALE_VERSION');
      Object.assign(location, { fence: { latitude, longitude, radius_m: body.radius_m }, version: location.version + 1 });
      return HttpResponse.json(location);
    }),
    http.delete('*/v1/people/work-locations/:location/fence', ({ params, request }) => {
      const location = job.locations.find((candidate) => candidate.id === params.location);
      if (!location) return notFound();
      if (Number(new URL(request.url).searchParams.get('expected_version')) !== location.version) return conflict('expected_version', 'STALE_VERSION');
      Object.assign(location, { fence: null, version: location.version + 1 });
      return HttpResponse.json(location);
    }),
    http.get('*/v1/time/punch-location-groups', () =>
      HttpResponse.json({ items: db.groups.map(withCounts).sort((a, b) => a.name_ar.localeCompare(b.name_ar, 'ar')) }),
    ),
    http.post('*/v1/time/punch-location-groups', async ({ request }) => {
      const body = (await request.json()) as PunchLocationGroupInput;
      const refused = checkGroup(body);
      if (refused) return refused;
      const created = addGroup(db);
      storeGroup(created, body);
      return HttpResponse.json(withCounts(created), { status: 201 });
    }),
    http.get('*/v1/time/punch-location-groups/:id', ({ params }) => {
      const group = db.groups.find((candidate) => candidate.id === params.id);
      return group ? HttpResponse.json(withCounts(group)) : notFound();
    }),
    http.put('*/v1/time/punch-location-groups/:id', async ({ params, request }) => {
      const group = db.groups.find((candidate) => candidate.id === params.id);
      if (!group) return notFound();
      const body = (await request.json()) as PunchLocationGroupInput;
      if (body.expected_version == null) return invalid('expected_version', 'REQUIRED');
      const refused = checkGroup(body, group);
      if (refused) return refused;
      if (body.expected_version !== group.version) return conflict('expected_version', 'STALE_VERSION');
      storeGroup(group, body);
      group.version += 1;
      return HttpResponse.json(withCounts(group));
    }),
    http.delete('*/v1/time/punch-location-groups/:id', ({ params, request }) => {
      const group = db.groups.find((candidate) => candidate.id === params.id);
      if (!group) return notFound();
      if (Number(new URL(request.url).searchParams.get('expected_version')) !== group.version) return conflict('expected_version', 'STALE_VERSION');
      if (withCounts(group).policy_count > 0) return conflict('id', 'IN_USE');
      db.groups = db.groups.filter((candidate) => candidate.id !== group.id);
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/time/employees/:id/punch-policy/effective', ({ params }) => {
      const found = employee(params.id);
      return found ? HttpResponse.json(effective(found)) : notFound();
    }),
    http.put('*/v1/time/employees/:id/punch-policy', async ({ params, request }) => {
      const found = employee(params.id);
      if (!found) return notFound();
      const body = (await request.json()) as { policy_id: string; expected_version: number | null };
      if (!locationPolicies().some((policy) => policy.id === body.policy_id)) return invalid('policy_id', 'UNKNOWN_ID');
      const own = db.overrides.get(found.id);
      if ((own?.version ?? null) !== body.expected_version) return conflict('expected_version', 'STALE_VERSION');
      db.overrides.set(found.id, { policy_id: body.policy_id, version: (own?.version ?? 0) + 1 });
      return HttpResponse.json(effective(found));
    }),
    http.delete('*/v1/time/employees/:id/punch-policy', ({ params, request }) => {
      const found = employee(params.id);
      const own = found ? db.overrides.get(found.id) : undefined;
      if (!found || !own) return notFound();
      if (Number(new URL(request.url).searchParams.get('expected_version')) !== own.version) return conflict('expected_version', 'STALE_VERSION');
      db.overrides.delete(found.id);
      return HttpResponse.json(effective(found));
    }),
    http.get('*/v1/time/punches/:id/position', ({ params }) => {
      db.positionReads.push(String(params.id));
      const position = db.positions.get(String(params.id));
      return position ? HttpResponse.json(position) : notFound();
    }),
    http.get('*/v1/time/employees/:id/devices', ({ params }) => {
      const found = employee(params.id);
      if (!found) return notFound();
      return HttpResponse.json({ employee_id: found.id, mode: db.bindingMode, items: db.devices.get(found.id) ?? [] });
    }),
    http.post('*/v1/time/employees/:id/devices/:device/release', async ({ params, request }) => {
      const found = employee(params.id);
      const row = found ? db.devices.get(found.id)?.find((candidate) => candidate.device.id === params.device) : undefined;
      if (!found || !row) return notFound();
      const { reason } = (await request.json()) as { reason: string };
      if (typeof reason !== 'string' || reason.length < 3 || reason.length > 300) return invalid('reason', 'INVALID_LENGTH');
      if (row.device.status !== 'ACTIVE') return conflict('status', 'NOT_ACTIVE');
      row.device = { ...row.device, status: 'RELEASED', ended_at: new Date().toISOString() };
      row.release_reason = reason;
      return HttpResponse.json(row.device);
    }),
  ];
}
