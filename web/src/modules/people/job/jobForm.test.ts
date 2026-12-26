import { describe, expect, it } from 'vitest';
import type { EmploymentPlacement } from './jobApi';
import {
  changedFields,
  firstOfNextMonth,
  jobChangeValues,
  jobServerErrors,
  toJobChange,
  toWorkLocation,
  validateJobChange,
  validateWorkLocation,
  wholeRefusal,
} from './jobForm';

const CURRENT: EmploymentPlacement = { org_unit_id: 'u1', position_id: 'p1', manager_id: null, work_location_id: 'w1' };
const TODAY = '2026-12-16';
const values = (over = {}) => ({ ...jobChangeValues(CURRENT, TODAY), reason: 'New branch', ...over });
const check = (over = {}) => validateJobChange(values(over), { current: CURRENT, today: TODAY, hireDate: '2020-01-01' });

describe('a change from a date', () => {
  it('sends only what differs; an emptied field goes as null', () => {
    expect(toJobChange(values({ position_id: 'p2', work_location_id: '', reason: ' New branch ' }), CURRENT)).toEqual({
      changes: [
        { field: 'POSITION', value: 'p2' },
        { field: 'WORK_LOCATION', value: null },
      ],
      effective_date: TODAY,
      reason: 'New branch',
    });
    expect(changedFields(values(), CURRENT)).toEqual([]);
  });

  it('wants something different, a possible day and a reason', () => {
    expect(check().org_unit_id).toBe('people:job.error.nothing');
    expect(check({ org_unit_id: 'u2' })).toEqual({});
    expect(check({ effective_date: '2019-12-31' }).effective_date).toBe('people:job.error.BEFORE_HIRE_DATE');
    expect(check({ effective_date: '2027-12-17' }).effective_date).toBeUndefined();
    expect(check({ effective_date: '2027-12-18' }).effective_date).toBe('people:job.error.TOO_FAR_AHEAD');
    expect(check({ effective_date: '' }).effective_date).toBe('people:form.error.date');
    expect(check({ reason: '  ' }).reason).toBe('people:form.error.required');
    expect(check({ reason: 'ab' }).reason).toBe('people:job.error.shortReason');
    expect(check({ reason: 'x'.repeat(501) }).reason).toBe('people:form.error.too_long');
  });

  it('puts a refusal of the second SENT change on its own field', () => {
    const sent = values({ position_id: 'p2', manager_id: 'm1' });
    expect(jobServerErrors([{ field: 'changes[1].value', code: 'MANAGER_CYCLE' }], sent, CURRENT)).toEqual({
      manager_id: 'people:job.error.MANAGER_CYCLE',
    });
    expect(jobServerErrors([{ field: 'changes[0].value', code: 'INVALID_REFERENCE' }], sent, CURRENT)).toEqual({
      position_id: 'people:form.error.invalid',
    });
    expect(wholeRefusal([{ field: 'employee_id', code: 'OWN_RECORD' }])).toBe('people:job.error.OWN_RECORD');
    expect(wholeRefusal([{ field: 'reason', code: 'INVALID_VALUE' }])).toBeNull();
  });

  it('moves a business unit and a grade like the other fields; an older placement without them sends nothing (T-0249)', () => {
    const placed = { ...CURRENT, business_unit_id: 'b1', grade_id: null };
    expect(changedFields(values(), CURRENT)).toEqual([]);
    expect(changedFields(jobChangeValues(placed, TODAY), placed)).toEqual([]);
    const sent = { ...jobChangeValues(placed, TODAY), reason: 'Promotion', business_unit_id: '', grade_id: 'g2' };
    expect(changedFields(sent, placed)).toEqual([
      { field: 'BUSINESS_UNIT', value: null },
      { field: 'GRADE', value: 'g2' },
    ]);
    expect(jobServerErrors([{ field: 'changes[1].value', code: 'VALUE_INACTIVE' }], sent, placed)).toEqual({
      grade_id: 'people:job.error.VALUE_INACTIVE',
    });
  });

  it('knows the first of next month over the end of a year', () => {
    expect(firstOfNextMonth('2026-12-16')).toBe('2027-01-01');
    expect(firstOfNextMonth('2026-08-31')).toBe('2026-09-01');
  });
});

it('a work location needs both names; Arabic digits in the code are written in Latin', () => {
  const form = { name_ar: 'فرع المثال', name_en: 'Example branch', city: ' ', code: 'B٢', area_id: '', time_zone: '' };
  expect(validateWorkLocation(form)).toEqual({});
  expect(toWorkLocation(form, 'ACTIVE')).toEqual({
    name_ar: 'فرع المثال',
    name_en: 'Example branch',
    city: null,
    code: 'B2',
    status: 'ACTIVE',
    area_id: null,
    time_zone: null,
  });
  // T-0249 S2: an area and a zone of its own go as they are.
  expect(toWorkLocation({ ...form, area_id: 'a1', time_zone: 'Asia/Dubai' }, 'ARCHIVED')).toMatchObject({ area_id: 'a1', time_zone: 'Asia/Dubai', status: 'ARCHIVED' });
  expect(validateWorkLocation({ ...form, name_en: '', code: 'a b' })).toEqual({
    name_en: 'people:form.error.required',
    code: 'people:form.error.code',
  });
});
