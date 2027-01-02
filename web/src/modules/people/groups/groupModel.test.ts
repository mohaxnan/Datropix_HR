import { describe, expect, it } from 'vitest';
import {
  type GroupValues,
  checkGroup,
  groupInput,
  groupValues,
  looseErrors,
  membershipInput,
  newCondition,
  personPath,
  serverErrors,
} from './groupModel';
import type { Group } from './groupsApi';

const UNIT = '0a000000-0000-4000-8000-000000000004';
const A = '0c000000-0000-4000-8000-000000000001';
const B = '0c000000-0000-4000-8000-000000000002';
const C = '0c000000-0000-4000-8000-000000000003';
const ref = (id: string) => ({ id, employee_code: 'E1', full_name_ar: 'أ', full_name_en: 'A' });

const values = (patch: Partial<GroupValues> = {}): GroupValues => ({ ...groupValues(null), name_ar: 'مجموعة', name_en: 'Group', ...patch });

describe('group form ↔ contract (T-0172)', () => {
  it('reads a saved group and writes the same definition back', () => {
    const group: Group = {
      id: 'g1',
      name_ar: 'العمليات',
      name_en: 'Operations',
      description: null,
      kind: 'DYNAMIC',
      rules: {
        include: [
          { conditions: [{ field: 'ORG_UNIT', ids: [UNIT] }, { field: 'PROBATION', in_probation: false }] },
          { conditions: [{ field: 'SERVICE_MONTHS', min: 60 }] },
        ],
        exclude: [{ conditions: [{ field: 'CONTRACT_TYPE', values: ['FIXED'] }] }],
      },
      people: [
        { employee: ref(A), mode: 'INCLUDE' },
        { employee: ref(B), mode: 'EXCLUDE' },
      ],
      manager: ref(C),
      extra_managers: [],
      member_count: 3,
      version: 4,
    };
    const input = groupInput(groupValues(group));
    expect(input).toEqual({
      name_ar: 'العمليات',
      name_en: 'Operations',
      description: null,
      manager_employee_id: C,
      extra_manager_ids: [],
      kind: 'DYNAMIC',
      rules: group.rules,
      people: [
        { employee_id: A, mode: 'INCLUDE' },
        { employee_id: B, mode: 'EXCLUDE' },
      ],
    });
  });

  // T-0243: the save is a full replace, so a manager the form does not send is a manager deleted.
  it('keeps the extra managers of a group when something else is edited', () => {
    const group: Group = {
      id: 'g1',
      name_ar: 'العمليات',
      name_en: 'Operations',
      description: null,
      kind: 'STATIC',
      rules: { include: [], exclude: [] },
      people: [{ employee: ref(A), mode: 'INCLUDE' }],
      manager: ref(C),
      extra_managers: [ref(A), ref(B)],
      member_count: 1,
      version: 4,
    };
    expect(groupInput({ ...groupValues(group), name_en: 'Field operations' }).extra_manager_ids).toEqual([A, B]);
  });

  // The server knows two fields more than the form offered: what they hold must survive a save.
  it('keeps a condition on everybody under a manager and one on a company field', () => {
    const rules = {
      include: [
        {
          conditions: [
            { field: 'UNDER_EMPLOYEE' as const, ids: [C] },
            { field: 'CUSTOM_FIELD' as const, field_id: 'f1', values: ['north'] },
          ],
        },
      ],
      exclude: [],
    };
    const group: Group = {
      id: 'g1', name_ar: 'أ', name_en: 'A', description: null, kind: 'DYNAMIC', rules, people: [], manager: null, extra_managers: [], member_count: 1, version: 1,
    };
    expect(groupInput(groupValues(group)).rules).toEqual(rules);
    expect(checkGroup(groupValues(group))).toEqual({});
  });

  it('sends only the members each field reads; months typed in Arabic digits', () => {
    const v = values({
      include: [
        {
          conditions: [
            { ...newCondition('SERVICE_MONTHS'), min: '١٢', ids: ['stray'] },
            { ...newCondition('CONTRACT_TYPE'), values: ['INDEFINITE'], min: '3' },
          ],
        },
      ],
    });
    expect(membershipInput(v).rules?.include?.[0]?.conditions).toEqual([
      { field: 'SERVICE_MONTHS', min: 12 },
      { field: 'CONTRACT_TYPE', values: ['INDEFINITE'] },
    ]);
  });

  it('a list of names sends no rule sets and nobody left out', () => {
    const v = values({ kind: 'STATIC', added: [A], excluded: [B] });
    expect(membershipInput(v)).toEqual({ kind: 'STATIC', people: [{ employee_id: A, mode: 'INCLUDE' }] });
  });
});

describe('checks keyed by the contract paths', () => {
  it('names the field of every problem like the server does', () => {
    const v = values({
      name_ar: ' ',
      include: [
        { conditions: [newCondition('POSITION'), { ...newCondition('SERVICE_MONTHS'), min: '12', max: '6' }, newCondition('CONTRACT_TYPE')] },
        { conditions: [] },
      ],
      exclude: [{ conditions: [{ ...newCondition('SERVICE_MONTHS'), min: '700' }] }],
    });
    expect(checkGroup(v)).toEqual({
      name_ar: 'groups.error.nameRequired',
      'rules.include[0].conditions[0].ids': 'groups.error.pickSome',
      'rules.include[0].conditions[1].max': 'groups.error.maxBeforeMin',
      'rules.include[0].conditions[2].values': 'groups.error.pickContract',
      'rules.include[1].conditions': 'groups.error.setSize',
      'rules.exclude[0].conditions[0].min': 'groups.error.monthsRange',
    });
  });

  it('needs one of the two months, and refuses a person named twice', () => {
    const v = values({ include: [{ conditions: [newCondition('SERVICE_MONTHS')] }], added: [A], excluded: [A] });
    expect(checkGroup(v)).toEqual({
      'rules.include[0].conditions[0].min': 'groups.error.monthsRequired',
      'people[1].employee_id': 'groups.error.personTwice',
    });
  });

  it('maps the server answer onto the same fields; a person left out is numbered after those added', () => {
    const v = values({ include: [{ conditions: [{ ...newCondition('ORG_UNIT'), ids: [UNIT] }, newCondition('MANAGER')] }], added: [A], excluded: [B, C] });
    expect(personPath(v, 'excluded', 1)).toBe('people[2].employee_id');
    const errors = serverErrors([
      { field: 'rules.include[0].conditions[1].ids', code: 'NOT_FOUND' },
      { field: 'people[2].mode', code: 'NOT_ALLOWED' },
      { field: 'name_en', code: 'DUPLICATE' },
      { field: 'rules.include', code: 'TOO_MANY' },
      { field: 'expected_version', code: 'STALE_VERSION' },
    ]);
    expect(errors).toEqual({
      'rules.include[0].conditions[1].ids': 'groups.error.notFound',
      'people[2].employee_id': 'groups.error.leftOutInStatic',
      name_en: 'groups.error.nameTaken',
      'rules.include': 'groups.error.tooManySets',
    });
    // Only the problem without a field of its own is said at the top.
    expect(looseErrors(errors, v)).toEqual(['groups.error.tooManySets']);
  });
});
