import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import {
  type PayGroup,
  groupIsOff,
  groupNameProblem,
  groupsOf,
  hasGroupChoice,
  hasOwnGroups,
  nameTaken,
  openGroupsOf,
  placeRefusal,
  showsRunGroup,
  turnOffRefusal,
} from './payGroupsModel';

const ENTITY = '0e000000-0000-4000-8000-000000000001';
const OTHER = '0e000000-0000-4000-8000-000000000002';

const group = (n: number, more: Partial<PayGroup> = {}): PayGroup => ({
  id: `9d100000-0000-4000-8000-00000000000${n}`,
  legal_entity_id: ENTITY,
  name_ar: `مجموعة ${n}`,
  name_en: null,
  is_default: false,
  active: true,
  created_at: '2026-01-01T08:00:00Z',
  ...more,
});

const MAIN = group(0, { is_default: true, name_ar: 'المجموعة الأساسية' });
const OTHER_MAIN = group(9, { is_default: true, legal_entity_id: OTHER, name_ar: 'المجموعة الأساسية' });

const failure = (code: string, details: Array<{ field: string; code: string }>): ApiFailure => ({ kind: 'error', code, requestId: null, details });
const conflict = (...details: Array<{ field: string; code: string }>) => failure('CONFLICT', details);

describe('pay groups of a legal entity (T-0250 S1)', () => {
  it('lists the groups of one entity only', () => {
    expect(groupsOf([MAIN, group(1), OTHER_MAIN], ENTITY).map(({ id }) => id)).toEqual([MAIN.id, group(1).id]);
    expect(groupsOf([MAIN], OTHER)).toEqual([]);
  });

  it('offers only the groups that are on', () => {
    expect(openGroupsOf([MAIN, group(1, { active: false }), group(2)], ENTITY).map(({ id }) => id)).toEqual([MAIN.id, group(2).id]);
  });

  it('a company with default groups only sees no group anywhere', () => {
    const defaults = [MAIN, OTHER_MAIN];
    expect(hasOwnGroups(defaults)).toBe(false);
    expect(hasOwnGroups(defaults, ENTITY)).toBe(false);
    expect(hasGroupChoice(defaults, ENTITY)).toBe(false);
    expect(showsRunGroup({ legal_entity_id: ENTITY, pay_group: { name_ar: MAIN.name_ar, name_en: null, is_default: true } }, defaults)).toBe(false);
  });

  it('names the group of a run once its entity has an own group, and never for another entity', () => {
    const groups = [MAIN, group(1), OTHER_MAIN];
    const mainRun = { name_ar: MAIN.name_ar, name_en: null, is_default: true };
    expect(hasOwnGroups(groups)).toBe(true);
    expect(hasOwnGroups(groups, ENTITY)).toBe(true);
    expect(hasOwnGroups(groups, OTHER)).toBe(false);
    expect(showsRunGroup({ legal_entity_id: ENTITY, pay_group: mainRun }, groups)).toBe(true);
    expect(showsRunGroup({ legal_entity_id: OTHER, pay_group: mainRun }, groups)).toBe(false);
    // An own group is named even before the list of groups is read.
    expect(showsRunGroup({ legal_entity_id: ENTITY, pay_group: { name_ar: 'عمال المصنع', name_en: null, is_default: false } }, [])).toBe(true);
    expect(showsRunGroup({ legal_entity_id: ENTITY, pay_group: null }, groups)).toBe(false);
    expect(showsRunGroup({ legal_entity_id: ENTITY }, groups)).toBe(false);
  });

  it('asks for the group of a new run only where an own group is on', () => {
    expect(hasGroupChoice([MAIN, group(1)], ENTITY)).toBe(true);
    expect(hasGroupChoice([MAIN, group(1, { active: false })], ENTITY)).toBe(false);
    expect(hasGroupChoice([MAIN, group(1)], OTHER)).toBe(false);
  });

  it('checks a name as the server does: 1-100 characters after trimming', () => {
    expect(groupNameProblem('  ', { required: true })).toBe('nameRequired');
    expect(groupNameProblem('  ', { required: false })).toBeNull();
    expect(groupNameProblem('عمال المصنع', { required: true })).toBeNull();
    expect(groupNameProblem('ع'.repeat(100), { required: true })).toBeNull();
    expect(groupNameProblem('ع'.repeat(101), { required: true })).toBe('nameLong');
    expect(groupNameProblem('a'.repeat(101), { required: false })).toBe('nameLong');
  });
});

describe('refusals of the pay-group routes', () => {
  it('reads why a group is not turned off, with the unrun month', () => {
    expect(turnOffRefusal(conflict({ field: 'active', code: 'GROUP_HAS_UNRUN_MONTHS' }, { field: 'unrun_month:2026-10', code: 'NO_RUN' }))).toEqual({
      code: 'GROUP_HAS_UNRUN_MONTHS',
      month: '2026-10',
    });
    // The detail is missing or is no month: the sentence without a month is used.
    expect(turnOffRefusal(conflict({ field: 'active', code: 'GROUP_HAS_UNRUN_MONTHS' }))).toEqual({ code: 'GROUP_HAS_UNRUN_MONTHS', month: null });
    expect(turnOffRefusal(conflict({ field: 'active', code: 'GROUP_HAS_UNRUN_MONTHS' }, { field: 'unrun_month:2026-13', code: 'NO_RUN' }))?.month).toBeNull();
    for (const code of ['HAS_MEMBERS', 'OPEN_RUN', 'DEFAULT_GROUP'] as const) {
      expect(turnOffRefusal(conflict({ field: 'active', code }))).toEqual({ code, month: null });
    }
  });

  it('leaves any other failure alone', () => {
    expect(turnOffRefusal(null)).toBeNull();
    expect(turnOffRefusal(conflict({ field: 'name_ar', code: 'DUPLICATE' }))).toBeNull();
    expect(turnOffRefusal(conflict({ field: 'status', code: 'OPEN_RUN' }))).toBeNull();
    expect(turnOffRefusal(failure('FORBIDDEN', [{ field: 'active', code: 'HAS_MEMBERS' }]))).toBeNull();
  });

  it('reads why an employee is not placed, with the month a run opened already', () => {
    expect(placeRefusal(conflict({ field: 'from_month', code: 'MONTH_OPENED' }, { field: 'opened_month:2026-12', code: 'DRAFT' }))).toEqual({
      code: 'MONTH_OPENED',
      month: '2026-12',
    });
    expect(placeRefusal(conflict({ field: 'from_month', code: 'MONTH_OPENED' }))).toEqual({ code: 'MONTH_OPENED', month: null });
    expect(placeRefusal(conflict({ field: 'pay_group_id', code: 'GROUP_OFF' }))).toEqual({ code: 'GROUP_OFF', month: null });
    expect(placeRefusal(conflict({ field: 'pay_group_id', code: 'ALREADY_IN_GROUP' }))).toEqual({ code: 'ALREADY_IN_GROUP', month: null });
    expect(placeRefusal(failure('VALIDATION_FAILED', [{ field: 'employee_id', code: 'NOT_IN_LEGAL_ENTITY' }]))).toEqual({ code: 'NOT_IN_LEGAL_ENTITY', month: null });
    expect(placeRefusal(failure('VALIDATION_FAILED', [{ field: 'from_month', code: 'INVALID_FORMAT' }]))).toBeNull();
    expect(placeRefusal(null)).toBeNull();
  });

  it('knows a taken name and a group that is off', () => {
    expect(nameTaken(conflict({ field: 'name_ar', code: 'DUPLICATE' }))).toBe(true);
    expect(nameTaken(conflict({ field: 'month', code: 'DUPLICATE' }))).toBe(false);
    expect(nameTaken(null)).toBe(false);
    expect(groupIsOff(conflict({ field: 'pay_group_id', code: 'GROUP_OFF' }))).toBe(true);
    expect(groupIsOff(conflict({ field: 'month', code: 'DUPLICATE' }))).toBe(false);
    expect(groupIsOff(null)).toBe(false);
  });
});
