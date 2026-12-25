import { describe, expect, it } from 'vitest';
import {
  emptyEntitlement,
  failureRefusalKey,
  lawRaisesAtFive,
  lowersBalance,
  refusalKey,
  serviceYears,
  surelyBelowLaw,
  termsText,
  toEntitlementInput,
  validateAssign,
  validateEntitlement,
} from './leaveEntitlementsModel';
import type { LeaveEntitlement, LeaveEntitlementChange } from './leaveTypes';

const base = { ...emptyEntitlement(false), name_ar: 'الاستحقاق', name_en: 'Plan' };

function plan(days: number, upgrade: LeaveEntitlement['upgrade'] = null): LeaveEntitlement {
  return { id: 'e1', name_ar: 'أ', name_en: 'A', days_per_year: days, upgrade, is_default: false, active: true, holder_count: 0 };
}

describe('entitlement form (T-0252 S1)', () => {
  it('starts at the law and accepts it', () => {
    expect(validateEntitlement(base)).toEqual({});
    expect(emptyEntitlement(true).is_default).toBe(true);
  });

  it.each([
    ['20', 'leave:ent.law.days'],
    ['367', 'leave:ent.daysMax'],
    ['abc', 'leave:types.wholeNumber'],
    ['', 'leave:form.required'],
  ])('refuses %s days a year', (days, key) => {
    expect(validateEntitlement({ ...base, days_per_year: days, has_upgrade: false }).days_per_year).toBe(key);
  });

  it('never lets an upgrade from five years on give fewer than 30, and wants it above the base', () => {
    expect(validateEntitlement({ ...base, after_years: '5', upgrade_days: '29' }).upgrade_days).toBe('leave:ent.law.upgrade');
    expect(validateEntitlement({ ...base, after_years: '3', upgrade_days: '25' }).upgrade_days).toBeUndefined();
    expect(validateEntitlement({ ...base, days_per_year: '26', after_years: '3', upgrade_days: '26' }).upgrade_days).toBe('leave:ent.upgradeNotMore');
    expect(validateEntitlement({ ...base, after_years: '51' }).after_years).toBe('leave:ent.afterRange');
  });

  it('refuses a switched-off default', () => {
    expect(validateEntitlement({ ...base, is_default: true, active: false }).is_default).toBe('leave:ent.defaultInactive');
  });

  it('says the law raises at five years only when the form does not', () => {
    expect(lawRaisesAtFive(base)).toBe(false);
    expect(lawRaisesAtFive({ ...base, has_upgrade: false })).toBe(true);
    expect(lawRaisesAtFive({ ...base, days_per_year: '30', has_upgrade: false })).toBe(false);
    // An upgrade before five years below 30 (u659-1): the law still raises it at five.
    expect(lawRaisesAtFive({ ...base, after_years: '3', upgrade_days: '25' })).toBe(true);
    expect(lawRaisesAtFive({ ...base, after_years: '3', upgrade_days: '30' })).toBe(false);
  });

  it('builds the contract body', () => {
    expect(toEntitlementInput({ ...base, days_per_year: '٢٦' }, null)).toEqual({
      name_ar: 'الاستحقاق',
      name_en: 'Plan',
      days_per_year: 26,
      upgrade: { after_years: 5, days_per_year: 30, audience: null },
      is_default: false,
      active: true,
    });
    expect(toEntitlementInput({ ...base, has_upgrade: false }, null).upgrade).toBeNull();
  });
});

describe('service and the law on assign', () => {
  it('counts whole years to the anniversary', () => {
    expect(serviceYears('2020-03-10', '2025-03-09')).toBe(4);
    expect(serviceYears('2020-03-10', '2025-03-10')).toBe(5);
    expect(serviceYears('2020-03-10', '2019-01-01')).toBe(0);
  });

  it('hides only what is surely below the law', () => {
    expect(surelyBelowLaw(plan(21), '2024-01-01', '2026-12-25')).toBe(false);
    expect(surelyBelowLaw(plan(21), '2020-01-01', '2026-12-25')).toBe(true);
    expect(surelyBelowLaw(plan(21, { after_years: 5, days_per_year: 30, audience: null }), '2020-01-01', '2026-12-25')).toBe(false);
    expect(surelyBelowLaw(plan(30), '2010-01-01', '2026-12-25')).toBe(false);
    // An upgrade limited to some holders: the server decides.
    expect(surelyBelowLaw(plan(21, { after_years: 5, days_per_year: 30, audience: { include: ['x'] } }), '2020-01-01', '2026-12-25')).toBe(false);
  });

  it('checks the assign date against hire and end dates', () => {
    const bounds = { hireDate: '2024-01-01', endDate: '2026-06-30' };
    expect(validateAssign({ entitlement_id: '', effective_from: '2023-12-31' }, bounds)).toEqual({
      entitlement_id: 'leave:form.required',
      effective_from: 'leave:error.BEFORE_HIRE_DATE',
    });
    expect(validateAssign({ entitlement_id: 'e1', effective_from: '2026-07-01' }, bounds).effective_from).toBe('leave:error.AFTER_EMPLOYMENT_END');
  });

  it('says terms in words', () => {
    expect(termsText({ days_per_year: 21, upgrade_after_years: 5, upgrade_days: 30 })).toEqual({ key: 'ent.termsUpgrade', values: { days: 21, upgradeDays: 30, count: 5 } });
    expect(termsText({ days_per_year: 26, upgrade_after_years: null, upgrade_days: null })).toEqual({ key: 'ent.terms', values: { days: 26 } });
  });
});

describe('refusals', () => {
  it.each([
    ['OWN_ENTITLEMENT', '', 'ent.refusal.SELF'],
    ['SELF_ASSIGNMENT', '', 'ent.refusal.SELF'],
    ['PAYROLL_LOCKED', 'effective_from', 'ent.refusal.PAYROLL_LOCKED'],
    ['BEFORE_LOCKED_PAY_RUN', 'effective_from', 'ent.refusal.PAYROLL_LOCKED'],
    ['AFTER_EMPLOYMENT_END', 'effective_from', 'ent.refusal.ENDED'],
    ['INACTIVE', 'employee_id', 'ent.refusal.ENDED'],
    // #658: the server's own names.
    ['EMPLOYEE_INACTIVE', 'employee_id', 'ent.refusal.EMPLOYEE_INACTIVE'],
    ['KEEPS_HIGHER_RATE', '', 'ent.refusal.KEEPS_HIGHER_RATE'],
    ['PAYROLL_BUSY', 'effective_from', 'ent.refusal.PAYROLL_BUSY'],
    ['OWN_ENTITLEMENT', 'employee_id', 'ent.refusal.SELF'],
    ['INACTIVE', 'entitlement_id', 'ent.refusal.INACTIVE'],
    ['NOT_FOUND', 'employee_id', 'ent.refusal.EMPLOYEE_NOT_FOUND'],
    ['BELOW_STATUTORY_MINIMUM', 'entitlement_id', 'ent.refusal.BELOW_STATUTORY_MINIMUM'],
    ['SOMETHING_NEW', '', null],
  ])('%s on %s', (code, field, key) => {
    expect(refusalKey(code, field)).toBe(key);
  });

  it('reads the field refusal first, then the failure code, else leaves it to the general message', () => {
    expect(failureRefusalKey({ kind: 'error', code: 'VALIDATION_FAILED', requestId: null, details: [{ field: 'effective_from', code: 'PAYROLL_LOCKED' }] })).toBe(
      'ent.refusal.PAYROLL_LOCKED',
    );
    expect(failureRefusalKey({ kind: 'denied', code: 'OWN_ENTITLEMENT', requestId: null, details: [] })).toBe('ent.refusal.SELF');
    expect(failureRefusalKey({ kind: 'denied', code: 'FORBIDDEN', requestId: null, details: [] })).toBeNull();
    expect(failureRefusalKey({ kind: 'error', code: 'NETWORK', requestId: null, details: [] })).toBeNull();
  });

  it('marks a drop of the available balance (q651-4)', () => {
    const change = { available_before_x100: 1000, available_after_x100: 900 } as LeaveEntitlementChange;
    expect(lowersBalance(change)).toBe(true);
    expect(lowersBalance({ ...change, available_after_x100: 1000 })).toBe(false);
  });
});
