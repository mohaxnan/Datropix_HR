import { describe, expect, it } from 'vitest';
import { companyLeaveType, defaultLeaveTypes } from '@/mocks/leaveHandlers';
import { typeToVersionValues } from './leaveModel';
import type { LeaveType } from './leaveTypes';
import {
  ALL_EMPLOYEES,
  audienceKind,
  audienceValuesOf,
  belowFloor,
  codeFromName,
  companyTypeServerErrors,
  emptyCompanyType,
  floorMessage,
  groupTypes,
  serverBelowFloor,
  toCreateInput,
  toLeaveAudience,
  validateCompanyType,
} from './leaveTypesModel';

const byCode = (code: string): LeaveType => [...defaultLeaveTypes(), companyLeaveType()].find((type) => type.code === code)!;
const valuesOf = (code: string) => typeToVersionValues(byCode(code), '2027-01-01');

describe('leave types list', () => {
  it('puts the law types first and the company types apart', () => {
    const { statutory, company } = groupTypes([...defaultLeaveTypes(), companyLeaveType()]);
    expect(statutory.map((type) => type.code)).toContain('ANNUAL');
    expect(company.map((type) => type.code)).toEqual(['co_training']);
  });

  it('says who may ask without naming anybody', () => {
    expect(audienceKind(null)).toBe('ALL');
    expect(audienceKind({})).toBe('ALL');
    expect(audienceKind({ include: ['00000000-0000-4000-8000-000000000001'] })).toBe('RULES');
    expect(audienceKind({ min_service_months: 6 })).toBe('RULES');
    // w-s631-2: a withheld audience reads "restricted", never "every active employee".
    expect(audienceKind(null, true)).toBe('HIDDEN');
    expect(audienceKind(null, false)).toBe('ALL');
  });
});

describe('the law minimum (T-0178 R9)', () => {
  it('accepts a version that gives the law or more', () => {
    expect(belowFloor({ ...valuesOf('ANNUAL'), annual_days: '25' }, byCode('ANNUAL').floor!)).toEqual([]);
    expect(belowFloor({ ...valuesOf('BEREAVEMENT'), max_days: '7' }, byCode('BEREAVEMENT').floor!)).toEqual([]);
  });

  it('refuses what gives less, field by field', () => {
    const annual = byCode('ANNUAL').floor!;
    expect(belowFloor({ ...valuesOf('ANNUAL'), annual_days: '15', pay_percent: '50', enabled: false }, annual)).toEqual([
      'enabled',
      'annual_days',
      'pay_percent',
    ]);
    const bereavement = byCode('BEREAVEMENT').floor!;
    expect(belowFloor({ ...valuesOf('BEREAVEMENT'), max_days: '3', event_rule: 'OPTIONAL', max_days_per_year: '10' }, bereavement)).toEqual([
      'max_days',
      'event_rule',
      'max_days_per_year',
    ]);
    // No maximum in the law: none may be set; no paper in the law: none may be asked.
    expect(belowFloor({ ...valuesOf('EXAM'), max_days: '5', paper_rule: 'ALWAYS' }, byCode('EXAM').floor!)).toEqual(['max_days', 'paper']);
  });

  it('lets only unpaid leave have a yearly limit', () => {
    expect(belowFloor({ ...valuesOf('UNPAID'), max_days_per_year: '20' }, byCode('UNPAID').floor!)).toEqual([]);
  });

  it('keeps a private or HR-only law type so', () => {
    const floor = { ...byCode('SICK').floor!, private: true, self_service: false };
    expect(belowFloor({ ...valuesOf('SICK'), private: false, self_service: true }, floor)).toEqual(['private', 'self_service']);
  });

  it('names the law value under the field', () => {
    const bereavement = byCode('BEREAVEMENT').floor!;
    expect(floorMessage('max_days', bereavement)).toEqual({ key: 'types.floor.max_days', values: { n: 5 } });
    expect(floorMessage('max_days', byCode('EXAM').floor!)).toEqual({ key: 'types.floor.max_days_none' });
    expect(floorMessage('gender', byCode('PATERNITY').floor!)).toEqual({ key: 'types.floor.gender_MALE' });
    expect(floorMessage('pay_percent', byCode('ANNUAL').floor!)).toEqual({ key: 'types.floor.pay', values: { pay: 100 } });
  });

  it('reads the server refusals', () => {
    expect(
      serverBelowFloor([
        { field: 'pay_bp', code: 'BELOW_STATUTORY_MINIMUM' },
        { field: 'once_per_employment', code: 'BELOW_STATUTORY_MINIMUM' },
        { field: 'pay_tiers', code: 'BELOW_STATUTORY_MINIMUM' },
        { field: 'name_ar', code: 'INVALID_VALUE' },
      ]),
    ).toEqual({ fields: ['pay_percent', 'once_per_employment'], other: true });
  });
});

describe('the company own type (T-0248 R10)', () => {
  it('makes the code from the English name', () => {
    expect(codeFromName('Training leave')).toBe('co_training_leave');
    expect(codeFromName('  Exam (external) ')).toBe('co_exam_external');
    expect(codeFromName('إجازة')).toBe('');
    expect(codeFromName('a'.repeat(40))).toBe(`co_${'a'.repeat(27)}`);
  });

  it('checks the form and builds the contract body', () => {
    const empty = emptyCompanyType('2027-01-01');
    expect(validateCompanyType(empty)).toEqual({ name_ar: 'leave:form.required', name_en: 'leave:form.required', code: 'leave:form.required' });
    const values = { ...empty, name_ar: 'إجازة تطوع', name_en: 'Volunteer leave', code: 'co_volunteer', max_days: '5', max_days_per_year: '3' };
    expect(validateCompanyType(values)).toEqual({ max_days_per_year: 'leave:types.create.yearBelowRequest' });
    expect(validateCompanyType({ ...values, code: 'VOLUNTEER', max_days_per_year: '400' })).toEqual({
      code: 'leave:types.create.codeInvalid',
      max_days_per_year: 'leave:types.dayRange',
    });
    expect(toCreateInput({ ...values, max_days_per_year: '10', paid: false, paper_rule: 'AFTER', paper_days: '2' }, null)).toEqual({
      code: 'co_volunteer',
      name_ar: 'إجازة تطوع',
      name_en: 'Volunteer leave',
      effective_from: '2027-01-01',
      day_count: 'WORKING',
      pay_bp: 0,
      max_days: 5,
      max_days_per_year: 10,
      once_per_employment: false,
      min_service_days: 0,
      event_rule: 'NONE',
      paper_after_days: 2,
      private: false,
      self_service: true,
      // T-0254 S1: a new type follows the company's request window.
      request_max_past_days: null,
      request_max_future_days: null,
      // T-0253: whole days only unless ticked.
      half_day_allowed: false,
      audience: null,
    });
  });

  it('turns the picker into an audience: everyone = null', () => {
    expect(toLeaveAudience(ALL_EMPLOYEES)).toBeNull();
    expect(toLeaveAudience({ ...ALL_EMPLOYEES, mode: 'rules', min_service_months: '700' })).toBeUndefined();
    expect(toLeaveAudience({ ...ALL_EMPLOYEES, mode: 'rules', min_service_months: '6' })).toMatchObject({ min_service_months: 6 });
    expect(audienceValuesOf({ min_service_months: 6 })).toMatchObject({ mode: 'rules', min_service_months: '6' });
    expect(audienceValuesOf(null)).toEqual(ALL_EMPLOYEES);
  });

  it('reads a taken code', () => {
    expect(companyTypeServerErrors([{ field: 'code', code: 'DUPLICATE' }])).toEqual({ code: 'leave:types.create.codeTaken' });
    expect(companyTypeServerErrors([{ field: 'max_days', code: 'OUT_OF_RANGE' }])).toEqual({ max_days: 'leave:error.OUT_OF_RANGE' });
  });
});
