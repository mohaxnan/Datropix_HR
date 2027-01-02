import { http, HttpResponse } from 'msw';
import { nameKey } from '@/modules/payroll/entryName';
import type { HourPolicy, HourPolicyEmployee, HourPolicyInput, HourPolicySaved, HourPolicyUpdate } from '@/modules/payroll/payrollTypes';
import type { TripMockPerson } from './tripPolicyHandlers';

/** The hour rate policies of the mock company (T-0285), with the rules of `payroll::hour_policies`. */
export interface HoursMock {
  policies: Array<Omit<HourPolicy, 'member_count'>>;
  /** Employee → the policy he was placed in. */
  placed: Map<string, string>;
  mayChange: boolean;
  seq: number;
}
export const createHoursMock = (): HoursMock => ({ policies: [], placed: new Map(), mayChange: true, seq: 0 });

const refused = (status: number, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code: { 400: 'VALIDATION_FAILED', 403: 'FORBIDDEN', 404: 'NOT_FOUND' }[status] ?? 'CONFLICT', message: 'x', request_id: 'mock', details } }, { status });

export function hourPolicyHandlers(db: HoursMock, people: () => readonly TripMockPerson[]) {
  const shown = (policy: HoursMock['policies'][number]): HourPolicy => ({ ...policy, member_count: [...db.placed.values()].filter((id) => id === policy.id).length });
  const ref = (id: string | undefined) => {
    const policy = db.policies.find((one) => one.id === id);
    return policy ? { id: policy.id, name_ar: policy.name_ar, name_en: policy.name_en, hours: policy.hours } : null;
  };
  const active = () => people().filter((person) => person.active);

  function wrongValues({ name_ar: ar, name_en: en, hours }: HourPolicyInput | HourPolicyUpdate, own: string | null) {
    const wrong = [...(ar?.trim() ? [] : [{ field: 'name_ar', code: 'REQUIRED' }]), ...(hours >= 3 && hours <= 12 ? [] : [{ field: 'hours', code: 'OUT_OF_RANGE' }])];
    if (wrong.length > 0) return refused(400, wrong);
    const others = db.policies.filter(({ id }) => id !== own);
    const clash = [
      ...(others.some((one) => nameKey(one.name_ar) === nameKey(ar)) ? [{ field: 'name_ar', code: 'NAME_TAKEN' }] : []),
      ...(en && others.some((one) => nameKey(one.name_en ?? '') === nameKey(en)) ? [{ field: 'name_en', code: 'NAME_TAKEN' }] : []),
      ...(others.some((one) => one.hours === hours) ? [{ field: 'hours', code: 'HOURS_TAKEN' }] : []),
    ];
    return clash.length > 0 ? refused(409, clash) : null;
  }
  function wrongPeople(ids: readonly string[], field: string) {
    const known = new Set(active().map(({ employee }) => employee.id));
    const wrong = ids.flatMap((id, n) => (known.has(id) ? [] : [{ field: `${field}[${n}]`, code: 'NOT_FOUND' }]));
    return wrong.length > 0 ? refused(400, wrong) : null;
  }
  function place(policy: HoursMock['policies'][number], ids: readonly string[]): HourPolicySaved {
    const moved = ids.flatMap((id) => {
      const from = ref(db.placed.get(id));
      const employee = people().find((person) => person.employee.id === id)!.employee;
      return from && from.id !== policy.id ? [{ employee, from }] : [];
    });
    for (const id of ids) db.placed.set(id, policy.id);
    if (policy.is_default) for (const one of db.policies) if (one !== policy) one.is_default = false;
    return { policy: shown(policy), moved };
  }

  return [
    http.get('*/v1/payroll/hour-policies', () => HttpResponse.json({ items: db.policies.toSorted((a, b) => a.hours - b.hours).map(shown), may_change: db.mayChange })),
    http.get('*/v1/payroll/hour-policies/employees', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const own = query.get('policy_id');
      if (own && !ref(own)) return refused(404);
      const q = query.get('q')?.trim().toLowerCase();
      const found = people()
        .filter((person) => (own ? db.placed.get(person.employee.id) === own : person.active))
        .filter(({ employee }) => !q || [employee.employee_code, employee.full_name_ar, employee.full_name_en].some((text) => text.toLowerCase().includes(q)))
        .toSorted((a, b) => a.employee.employee_code.localeCompare(b.employee.employee_code, 'en', { numeric: true }));
      const after = query.get('cursor');
      const start = after ? found.findIndex(({ employee }) => employee.id === after) + 1 : 0;
      if (after && start === 0) return refused(400, [{ field: 'cursor', code: 'INVALID_VALUE' }]);
      const end = start + Number(query.get('limit') ?? 50);
      const items = found
        .slice(start, end)
        .map(({ employee, active: isActive, position }): HourPolicyEmployee => ({ employee, active: isActive, job_title_ar: position?.name_ar ?? null, job_title_en: position?.name_en ?? null, policy: ref(db.placed.get(employee.id)) }));
      const more = end < found.length;
      return HttpResponse.json({ total: found.length, items, page: { has_more: more, next_cursor: more ? items.at(-1)!.employee.id : null } });
    }),
    http.post('*/v1/payroll/hour-policies', async ({ request }) => {
      if (!db.mayChange) return refused(403);
      const { employee_ids: some = [], all_employees: all, ...values } = (await request.json()) as HourPolicyInput;
      const wrong = wrongValues(values, null) ?? wrongPeople(some, 'employee_ids');
      if (wrong) return wrong;
      const policy = { id: `0e850000-0000-4000-8000-${String((db.seq += 1)).padStart(12, '0')}`, name_ar: values.name_ar, name_en: values.name_en ?? null, hours: values.hours, is_default: values.is_default, version: 1 };
      db.policies.push(policy);
      return HttpResponse.json(place(policy, all ? active().map(({ employee }) => employee.id) : some), { status: 201 });
    }),
    http.put('*/v1/payroll/hour-policies/:id', async ({ params, request }) => {
      if (!db.mayChange) return refused(403);
      const { add_employee_ids: add = [], remove_employee_ids: remove = [], all_employees: all, expected_version: version, ...values } = (await request.json()) as HourPolicyUpdate;
      const policy = db.policies.find(({ id }) => id === params.id);
      if (!policy) return refused(404);
      if (policy.version !== version) return refused(409, [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      const wrong = wrongValues({ ...values, expected_version: version }, policy.id) ?? wrongPeople(add, 'add_employee_ids');
      if (wrong) return wrong;
      Object.assign(policy, { name_ar: values.name_ar, name_en: values.name_en ?? null, hours: values.hours, is_default: values.is_default, version: version + 1 });
      for (const id of remove) if (db.placed.get(id) === policy.id) db.placed.delete(id);
      return HttpResponse.json(place(policy, all ? active().map(({ employee }) => employee.id) : add));
    }),
    http.delete('*/v1/payroll/hour-policies/:id', ({ params, request }) => {
      const policy = db.policies.find(({ id }) => id === params.id);
      if (!policy) return refused(404);
      if (policy.version !== Number(new URL(request.url).searchParams.get('expected_version'))) return refused(409, [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      if (policy.is_default) return refused(409, [{ field: 'policy_id', code: 'DEFAULT_POLICY' }]);
      db.policies.splice(db.policies.indexOf(policy), 1);
      for (const [employee, id] of db.placed) if (id === policy.id) db.placed.delete(employee);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
