import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Schemas } from '@datropix/api-client';
import type { ApprovalsDb } from './approvalsHandlers';
import { errorBody } from './employeeFileHandlers';
import { MOCK_LEGAL_ENTITIES, type PeopleDb } from './peopleData';

/**
 * Employee groups (T-0172) as the server answers them (`people::groups`): rule sets ORed, conditions ANDed,
 * a person left out by name or by an exclude set is never a member, a person added by name is a member
 * otherwise. Ids, codes and dates only. SYNTHETIC data.
 */

type Condition = Schemas['GroupCondition'];
type Rules = Schemas['GroupRules'];
type Kind = Schemas['GroupKind'];
type Named = { employee_id: string; mode: Schemas['NamedMode'] };
type Detail = { field: string; code: string };

export interface StoredGroup {
  id: string;
  name_ar: string;
  name_en: string;
  description: string | null;
  kind: Kind;
  rules: Rules;
  people: Named[];
  manager_employee_id: string | null;
  /** Unset = none. */
  extra_manager_ids?: string[];
  version: number;
}

export interface GroupsDb {
  groups: StoredGroup[];
  seq: number;
  /** Settings that name a group (the approvals mock knows its request types). Unset = none. */
  usesOf?: (groupId: string) => Array<Schemas['GroupUse']>;
  /** The employees the reader may read (a team-only reader); unset = the whole company. */
  reach?: (employeeId: string) => boolean;
  /** The reader holds people.employee.read / write for the whole company (list, get, uses, writes). */
  companyRead?: boolean;
  companyWrite?: boolean;
}

const MAX_IDS = 50;
const MAX_MONTHS = 600;
const groupId = (n: number) => `0f700000-0000-4000-8000-${String(n).padStart(12, '0')}`;

/** Two groups of the synthetic company: one by rules (with a person left out), one by names. */
export function createGroupsDb(people: Pick<PeopleDb, 'employees' | 'orgUnits'>, { seed = true }: { seed?: boolean } = {}): GroupsDb {
  const db: GroupsDb = { groups: [], seq: 0 };
  if (!seed) return db;
  const operations = people.orgUnits.find((unit) => unit.code === 'U4')?.id;
  const [first, second, third, fourth] = people.employees;
  if (operations && first && second && third && fourth) {
    db.groups.push({
      id: groupId(++db.seq),
      name_ar: 'العمليات بعد فترة التجربة',
      name_en: 'Operations past probation',
      description: 'كل من في العمليات وفروعها وانتهت تجربته، ومن له خمس سنوات فأكثر.',
      kind: 'DYNAMIC',
      rules: {
        include: [
          { conditions: [{ field: 'ORG_UNIT', ids: [operations] }, { field: 'PROBATION', in_probation: false }] },
          { conditions: [{ field: 'SERVICE_MONTHS', min: 60 }] },
        ],
        exclude: [],
      },
      people: [{ employee_id: fourth.id, mode: 'EXCLUDE' }],
      manager_employee_id: first.id,
      extra_manager_ids: [second.id],
      version: 1,
    });
    db.groups.push({
      id: groupId(++db.seq),
      name_ar: 'لجنة السلامة',
      name_en: 'Safety committee',
      description: null,
      kind: 'STATIC',
      rules: { include: [], exclude: [] },
      people: [
        { employee_id: second.id, mode: 'INCLUDE' },
        { employee_id: third.id, mode: 'INCLUDE' },
      ],
      manager_employee_id: null,
      version: 1,
    });
  }
  return db;
}

/** Full months from `from` to `to` (civil dates), like `approvals::audience::full_months`. */
function fullMonths(from: string, to: string): number {
  const [y1, m1, d1] = from.split('-').map(Number) as [number, number, number];
  const [y2, m2, d2] = to.split('-').map(Number) as [number, number, number];
  return (y2 - y1) * 12 + (m2 - m1) - (d2 < d1 ? 1 : 0);
}

type Why = { reason: 'NAMED'; rule_set: null } | { reason: 'RULE_SET'; rule_set: number };

/** Who the definition holds today and why: ACTIVE employees only, oldest hire first. */
export function membersOf(people: PeopleDb, definition: { kind: Kind; rules?: Rules; people?: Named[] }) {
  const units = (id: string) => {
    const chain: string[] = [];
    let current = people.orgUnits.find((unit) => unit.id === id);
    while (current && !chain.includes(current.id)) {
      chain.push(current.id);
      current = people.orgUnits.find((unit) => unit.id === current!.parent_id);
    }
    return chain;
  };
  const above = (managerId: string | null) => {
    const chain: string[] = [];
    let current = managerId;
    while (current && !chain.includes(current)) {
      chain.push(current);
      current = people.employees.find((employee) => employee.id === current)?.manager_id ?? null;
    }
    return chain;
  };
  const named = new Map((definition.people ?? []).map((person) => [person.employee_id, person.mode]));
  const rules = definition.kind === 'STATIC' ? { include: [], exclude: [] } : (definition.rules ?? {});
  const result: Array<{ employee: (typeof people.employees)[number]; why: Why }> = [];
  for (const employee of people.employees) {
    if (employee.status !== 'ACTIVE') continue;
    const contract = [...(people.contracts.get(employee.id) ?? [])].sort((a, b) => a.start_date.localeCompare(b.start_date)).at(-1);
    const holds = (condition: Condition) => {
      const ids = condition.ids ?? [];
      switch (condition.field) {
        case 'LEGAL_ENTITY':
          return ids.includes(employee.legal_entity_id);
        case 'ORG_UNIT':
          return units(employee.org_unit_id ?? '').some((unit) => ids.includes(unit));
        case 'WORK_LOCATION':
          return ids.includes(people.job.places.get(employee.id) ?? '');
        case 'POSITION':
          return ids.includes(employee.position_id ?? '');
        case 'MANAGER':
          return ids.includes(employee.manager_id ?? '');
        case 'UNDER_EMPLOYEE':
          return above(employee.manager_id).some((id) => ids.includes(id));
        case 'CUSTOM_FIELD': {
          const value = people.customFields.values.get(employee.id)?.get(condition.field_id ?? '')?.value;
          return (value?.option_ids ?? []).some((choice) => (condition.values ?? []).includes(choice));
        }
        case 'CONTRACT_TYPE':
          return !!contract && (condition.values ?? []).includes(contract.contract_type);
        case 'SERVICE_MONTHS': {
          const months = fullMonths(employee.hire_date, people.today);
          return (condition.min == null || months >= condition.min) && (condition.max == null || months <= condition.max);
        }
        case 'PROBATION': {
          const inProbation = !!contract?.probation_end_date && people.today <= contract.probation_end_date;
          return condition.in_probation === inProbation;
        }
      }
    };
    const setHolds = (set: { conditions: Condition[] }) => set.conditions.length > 0 && set.conditions.every(holds);
    const byName = named.get(employee.id);
    if (byName === 'EXCLUDE' || (rules.exclude ?? []).some(setHolds)) continue;
    if (byName === 'INCLUDE') {
      result.push({ employee, why: { reason: 'NAMED', rule_set: null } });
      continue;
    }
    const index = (rules.include ?? []).findIndex(setHolds);
    if (index >= 0) result.push({ employee, why: { reason: 'RULE_SET', rule_set: index } });
  }
  return result.sort((a, b) => a.employee.hire_date.localeCompare(b.employee.hire_date));
}

const ref = ({ id, employee_code, full_name_ar, full_name_en }: PeopleDb['employees'][number]) => ({ id, employee_code, full_name_ar, full_name_en });

/** The checks of `people::groups::checked` (shape and references), in the server's paths and codes. */
function problemsOf(people: PeopleDb, input: Schemas['GroupInput'] | Schemas['GroupMembershipInput'], withNames: boolean): Detail[] {
  const problems: Detail[] = [];
  if (withNames) {
    const named = input as Schemas['GroupInput'];
    for (const field of ['name_ar', 'name_en'] as const) {
      const value = (named[field] ?? '').trim();
      if (!value) problems.push({ field, code: 'REQUIRED' });
      else if (value.length > 200) problems.push({ field, code: 'TOO_LONG' });
    }
    if (named.description && named.description.trim().length > 1000) problems.push({ field: 'description', code: 'TOO_LONG' });
    if (named.manager_employee_id) {
      const manager = people.employees.find((employee) => employee.id === named.manager_employee_id);
      if (!manager) problems.push({ field: 'manager_employee_id', code: 'NOT_FOUND' });
      else if (manager.status !== 'ACTIVE') problems.push({ field: 'manager_employee_id', code: 'INACTIVE' });
    }
    const extras = named.extra_manager_ids ?? [];
    if (extras.length > 10) problems.push({ field: 'extra_manager_ids', code: 'TOO_MANY' });
    if (extras.length > 0 && !named.manager_employee_id) problems.push({ field: 'manager_employee_id', code: 'REQUIRED' });
    extras.forEach((id, i) => {
      const extra = people.employees.find((employee) => employee.id === id);
      const code = !extra ? 'NOT_FOUND' : extra.status !== 'ACTIVE' ? 'INACTIVE' : id === named.manager_employee_id || extras.indexOf(id) < i ? 'DUPLICATE' : null;
      if (code) problems.push({ field: `extra_manager_ids[${i}]`, code });
    });
  }
  const rules = input.rules ?? {};
  const known: Record<string, (id: string) => boolean> = {
    LEGAL_ENTITY: (id) => MOCK_LEGAL_ENTITIES.some((entity) => entity.id === id),
    ORG_UNIT: (id) => people.orgUnits.some((unit) => unit.id === id),
    WORK_LOCATION: (id) => people.job.locations.some((place) => place.id === id),
    POSITION: (id) => people.positions.some((position) => position.id === id),
    MANAGER: (id) => people.employees.some((employee) => employee.id === id),
    UNDER_EMPLOYEE: (id) => people.employees.some((employee) => employee.id === id),
  };
  for (const side of ['include', 'exclude'] as const) {
    const sets = rules[side] ?? [];
    if (sets.length > 20) problems.push({ field: `rules.${side}`, code: 'TOO_MANY' });
    sets.forEach((set, s) => {
      if (set.conditions.length === 0 || set.conditions.length > 10) problems.push({ field: `rules.${side}[${s}].conditions`, code: 'INVALID_VALUE' });
      set.conditions.forEach((condition, c) => {
        const path = `rules.${side}[${s}].conditions[${c}]`;
        const ids = condition.ids ?? [];
        const check = known[condition.field];
        if (check) {
          if (ids.length === 0 || ids.length > MAX_IDS) problems.push({ field: `${path}.ids`, code: 'INVALID_VALUE' });
          else if (!ids.every(check)) problems.push({ field: `${path}.ids`, code: 'NOT_FOUND' });
        }
        if (condition.field === 'CUSTOM_FIELD') {
          const field = people.customFields.fields.find((one) => one.id === condition.field_id && !one.archived);
          const values = condition.values ?? [];
          if (!condition.field_id) problems.push({ field: `${path}.field_id`, code: 'REQUIRED' });
          else if (!field) problems.push({ field: `${path}.field_id`, code: 'NOT_FOUND' });
          if (values.length === 0 || values.length > 100) problems.push({ field: `${path}.values`, code: 'INVALID_VALUE' });
          else if (field && !values.every((value) => field.options.some((option) => option.id === value))) problems.push({ field: `${path}.values`, code: 'NOT_FOUND' });
        }
        if (condition.field === 'CONTRACT_TYPE') {
          const values = condition.values ?? [];
          if (values.length === 0 || !values.every((value) => value === 'FIXED' || value === 'INDEFINITE')) problems.push({ field: `${path}.values`, code: 'INVALID_VALUE' });
        }
        if (condition.field === 'SERVICE_MONTHS') {
          const { min, max } = condition;
          if (min == null && max == null) problems.push({ field: `${path}.min`, code: 'REQUIRED' });
          else if ((min ?? 0) > MAX_MONTHS || (max ?? 0) > MAX_MONTHS) problems.push({ field: `${path}.min`, code: 'OUT_OF_RANGE' });
          else if (min != null && max != null && min > max) problems.push({ field: `${path}.max`, code: 'BEFORE_MIN' });
        }
        if (condition.field === 'PROBATION' && condition.in_probation == null) problems.push({ field: `${path}.in_probation`, code: 'REQUIRED' });
      });
    });
  }
  if (input.kind === 'STATIC' && ((rules.include ?? []).length > 0 || (rules.exclude ?? []).length > 0)) problems.push({ field: 'rules', code: 'NOT_ALLOWED' });
  const named = input.people ?? [];
  if (named.length > 500) problems.push({ field: 'people', code: 'TOO_MANY' });
  const seen = new Set<string>();
  named.forEach((person, i) => {
    if (seen.has(person.employee_id)) problems.push({ field: `people[${i}].employee_id`, code: 'DUPLICATE' });
    seen.add(person.employee_id);
    if (input.kind === 'STATIC' && person.mode === 'EXCLUDE') problems.push({ field: `people[${i}].mode`, code: 'NOT_ALLOWED' });
    if (!people.employees.some((employee) => employee.id === person.employee_id)) problems.push({ field: `people[${i}].employee_id`, code: 'NOT_FOUND' });
  });
  return problems;
}

/** Request types offered to a group are its uses; the approvals mock refuses an audience naming an unknown group. */
export function linkGroupsToApprovals(groups: GroupsDb, approvals: Pick<ApprovalsDb, 'types' | 'chains' | 'groupIds'>) {
  approvals.groupIds = () => groups.groups.map((group) => group.id);
  groups.usesOf = (id) => {
    const inPath = (type: { id: string }) => approvals.chains.some((chain) => chain.request_type_id === type.id && JSON.stringify(chain.condition ?? null).includes(id));
    const uses = (kind: 'REQUEST_TYPE_AUDIENCE' | 'APPROVAL_PATH_CONDITION', types: typeof approvals.types) =>
      types.map((type) => ({ kind, id: type.id, code: type.code ?? null, name_ar: type.name_ar, name_en: type.name_en }));
    return [
      ...uses('REQUEST_TYPE_AUDIENCE', approvals.types.filter((type) => type.audience?.group_ids?.includes(id))),
      ...uses('APPROVAL_PATH_CONDITION', approvals.types.filter(inPath)),
    ];
  };
}

export function createGroupsHandlers(people: PeopleDb): RequestHandler[] {
  const db = people.groups;
  const find = (id: unknown) => db.groups.find((group) => group.id === id);
  const employee = (id: string | null) => {
    const found = id ? people.employees.find((candidate) => candidate.id === id) : undefined;
    return found ? ref(found) : null;
  };
  const count = (group: StoredGroup) => membersOf(people, group).length;
  const summary = (group: StoredGroup) => ({
    id: group.id,
    name_ar: group.name_ar,
    name_en: group.name_en,
    description: group.description,
    kind: group.kind,
    manager: employee(group.manager_employee_id),
    extra_managers: (group.extra_manager_ids ?? []).flatMap((id) => employee(id) ?? []).sort((a, b) => a.employee_code.localeCompare(b.employee_code)),
    member_count: count(group),
    version: group.version,
  });
  const full = (group: StoredGroup) => ({
    ...summary(group),
    rules: structuredClone(group.rules),
    people: group.people.flatMap((person) => {
      const found = employee(person.employee_id);
      return found ? [{ employee: found, mode: person.mode }] : [];
    }),
  });
  const members = (definition: { kind: Kind; rules?: Rules; people?: Named[] }) => {
    const all = membersOf(people, definition);
    const visible = db.reach ? all.filter(({ employee: person }) => db.reach!(person.id)) : all;
    return {
      items: visible.slice(0, 1000).map(({ employee: person, why }) => ({ employee: ref(person), ...why })),
      total: visible.length,
      limited: !!db.reach,
    };
  };
  const denied = () => errorBody(403, 'FORBIDDEN');
  const mayRead = () => db.companyRead !== false;
  const mayWrite = () => db.companyWrite !== false;
  const duplicate = (input: Schemas['GroupInput'], self: string | null) => {
    const clash = (field: 'name_ar' | 'name_en') =>
      db.groups.some((group) => group.id !== self && group[field].trim().toLowerCase() === input[field].trim().toLowerCase());
    return (['name_ar', 'name_en'] as const).filter(clash).map((field) => ({ field, code: 'DUPLICATE' }));
  };
  const stored = (input: Schemas['GroupInput']): Omit<StoredGroup, 'id' | 'version'> => ({
    name_ar: input.name_ar.trim(),
    name_en: input.name_en.trim(),
    description: input.description?.trim() || null,
    kind: input.kind,
    rules: input.kind === 'STATIC' ? { include: [], exclude: [] } : { include: input.rules?.include ?? [], exclude: input.rules?.exclude ?? [] },
    people: (input.people ?? []).map(({ employee_id, mode }) => ({ employee_id, mode })),
    manager_employee_id: input.manager_employee_id ?? null,
    // Like the server: left out = none.
    extra_manager_ids: input.extra_manager_ids ?? [],
  });
  const stale = (group: StoredGroup, url: string) => Number(new URL(url).searchParams.get('expected_version')) !== group.version;

  return [
    http.get('*/v1/people/groups', () => {
      if (!mayRead()) return denied();
      const items = [...db.groups].sort((a, b) => a.name_ar.localeCompare(b.name_ar, 'ar')).map(summary);
      return HttpResponse.json({ items });
    }),
    http.post('*/v1/people/groups/preview', async ({ request }) => {
      const input = (await request.json()) as Schemas['GroupMembershipInput'];
      const problems = problemsOf(people, input, false);
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      return HttpResponse.json(members(input));
    }),
    http.post('*/v1/people/groups', async ({ request }) => {
      if (!mayWrite()) return denied();
      const input = (await request.json()) as Schemas['GroupInput'];
      const problems = problemsOf(people, input, true);
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      const clash = duplicate(input, null);
      if (clash.length > 0) return errorBody(409, 'CONFLICT', clash);
      const group: StoredGroup = { id: groupId(++db.seq), version: 1, ...stored(input) };
      db.groups.push(group);
      return HttpResponse.json(full(group), { status: 201 });
    }),
    http.get('*/v1/people/groups/:id', ({ params }) => {
      if (!mayRead()) return denied();
      const group = find(params.id);
      return group ? HttpResponse.json(full(group)) : errorBody(404, 'NOT_FOUND');
    }),
    http.put('*/v1/people/groups/:id', async ({ params, request }) => {
      if (!mayWrite()) return denied();
      const group = find(params.id);
      if (!group) return errorBody(404, 'NOT_FOUND');
      if (stale(group, request.url)) return errorBody(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      const input = (await request.json()) as Schemas['GroupInput'];
      const problems = problemsOf(people, input, true);
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      const clash = duplicate(input, group.id);
      if (clash.length > 0) return errorBody(409, 'CONFLICT', clash);
      const next = stored(input);
      const { id, version, ...before } = group;
      if (JSON.stringify(before) !== JSON.stringify(next)) Object.assign(group, next, { id, version: version + 1 });
      return HttpResponse.json(full(group));
    }),
    http.delete('*/v1/people/groups/:id', ({ params, request }) => {
      if (!mayWrite()) return denied();
      const group = find(params.id);
      if (!group) return errorBody(404, 'NOT_FOUND');
      if (stale(group, request.url)) return errorBody(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
      if ((db.usesOf?.(group.id) ?? []).length > 0) return errorBody(409, 'CONFLICT', [{ field: 'id', code: 'IN_USE' }]);
      db.groups = db.groups.filter((candidate) => candidate.id !== group.id);
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/people/groups/:id/members', ({ params }) => {
      const group = find(params.id);
      return group ? HttpResponse.json(members(group)) : errorBody(404, 'NOT_FOUND');
    }),
    http.get('*/v1/people/groups/:id/uses', ({ params }) => {
      if (!mayRead()) return denied();
      const group = find(params.id);
      return group ? HttpResponse.json({ items: db.usesOf?.(group.id) ?? [] }) : errorBody(404, 'NOT_FOUND');
    }),
  ];
}
