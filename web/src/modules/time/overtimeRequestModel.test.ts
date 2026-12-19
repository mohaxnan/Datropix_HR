import { describe, expect, it } from 'vitest';
import {
  fieldsOf,
  mayWithdrawOvertime,
  minutesOf,
  offerOf,
  readOvertimeFacts,
  readRefusal,
  validateOvertime,
} from './overtimeRequestModel';

const TODAY = '2026-12-19';
const valid = { work_date: '2026-12-21', hours: '2', minutes: '', reason: 'Stock count' };

describe('overtime request rules (T-0207 slice 2)', () => {
  it('hours and minutes → minutes; Arabic digits read; nothing typed is null', () => {
    expect(minutesOf({ hours: '2', minutes: '30' })).toBe(150);
    expect(minutesOf({ hours: '', minutes: '45' })).toBe(45);
    expect(minutesOf({ hours: '٣', minutes: '' })).toBe(180);
    expect(minutesOf({ hours: '', minutes: '' })).toBeNull();
    expect(minutesOf({ hours: '1', minutes: '60' })).toBeNull();
    expect(minutesOf({ hours: 'x', minutes: '' })).toBeNull();
    expect(fieldsOf(135)).toEqual({ hours: '2', minutes: '15' });
  });

  it('the form checks the day, the amount (1 minute to 24 hours) and the reason', () => {
    expect(validateOvertime(valid, TODAY)).toEqual({});
    expect(validateOvertime({ ...valid, work_date: '' }, TODAY)).toEqual({ work_date: 'time:form.required' });
    expect(validateOvertime({ ...valid, work_date: '2027-03-01' }, TODAY)).toEqual({ work_date: 'time:overtime.refused.TOO_FAR_AHEAD' });
    expect(validateOvertime({ ...valid, hours: '' }, TODAY)).toEqual({ hours: 'time:form.required' });
    expect(validateOvertime({ ...valid, hours: '0', minutes: '0' }, TODAY)).toEqual({ hours: 'time:overtime.form.range' });
    expect(validateOvertime({ ...valid, hours: '25' }, TODAY)).toEqual({ hours: 'time:overtime.form.range' });
    expect(validateOvertime({ ...valid, hours: '24', minutes: '0' }, TODAY)).toEqual({});
    expect(validateOvertime({ ...valid, minutes: '61' }, TODAY)).toEqual({ minutes: 'time:overtime.form.minutesInvalid' });
    expect(validateOvertime({ ...valid, reason: '  ' }, TODAY)).toEqual({ reason: 'time:form.required' });
    expect(validateOvertime({ ...valid, reason: 'x'.repeat(501) }, TODAY)).toEqual({ reason: 'time:form.invalid' });
  });

  it('every refusal of the contract lands at its field, or as a sentence of its own', () => {
    expect(
      readRefusal([
        { field: 'work_date', code: 'ALREADY_ASKED' },
        { field: 'minutes', code: 'BELOW_MINIMUM' },
        { field: 'reason', code: 'INVALID_VALUE' },
      ]),
    ).toEqual({
      errors: { work_date: 'time:overtime.refused.ALREADY_ASKED', hours: 'time:overtime.refused.BELOW_MINIMUM', reason: 'time:overtime.refused.REASON' },
      general: [],
    });
    expect(readRefusal([{ field: 'minutes', code: 'INVALID_VALUE' }]).errors).toEqual({ hours: 'time:overtime.form.range' });
    expect(readRefusal([{ field: 'employee_id', code: 'NOT_LINKED' }])).toEqual({ errors: {}, general: ['time:overtime.refused.NOT_LINKED'] });
    expect(readRefusal([{ field: 'work_date', code: 'NEW_CODE' }]).errors).toEqual({ work_date: 'time:form.invalid' });
  });

  it('the sheet offers the smaller of the asked and the worked minutes; unknown while the day is not over', () => {
    expect(offerOf(180, 120)).toBe(120);
    expect(offerOf(60, 120)).toBe(60);
    expect(offerOf(60, null)).toBeNull();
    expect(offerOf(60, 0)).toBe(0);
  });

  it('reads only the facts the server documents', () => {
    expect(readOvertimeFacts({ work_date: '2026-12-10', minutes: 120, worked_minutes: 90 })).toEqual({ work_date: '2026-12-10', minutes: 120, worked_minutes: 90 });
    expect(readOvertimeFacts({ work_date: '2026-02-30', minutes: -1 })).toEqual({ work_date: null, minutes: null, worked_minutes: null });
    expect(readOvertimeFacts(null)).toEqual({ work_date: null, minutes: null, worked_minutes: null });
  });

  it('his own before its day, HR anybody else\'s at any time; only an approved one', () => {
    const own = { status: 'APPROVED' as const, employee_id: 'e1', work_date: '2026-12-20' };
    const employee = { me: 'e1', submits: true, manages: false };
    expect(mayWithdrawOvertime(own, employee, TODAY)).toBe(true);
    expect(mayWithdrawOvertime({ ...own, work_date: TODAY }, employee, TODAY)).toBe(false);
    expect(mayWithdrawOvertime({ ...own, work_date: TODAY }, { ...employee, manages: true }, TODAY)).toBe(false);
    expect(mayWithdrawOvertime({ ...own, employee_id: 'e2', work_date: '2026-12-01' }, { ...employee, manages: true }, TODAY)).toBe(true);
    expect(mayWithdrawOvertime({ ...own, employee_id: 'e2' }, employee, TODAY)).toBe(false);
    expect(mayWithdrawOvertime({ ...own, status: 'PENDING' }, employee, TODAY)).toBe(false);
    expect(mayWithdrawOvertime(own, { ...employee, me: null }, TODAY)).toBe(false);
  });
});
