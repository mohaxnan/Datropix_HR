import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { refusalOf } from '@/modules/approvals/standIn';
import {
  EMPTY_HOLIDAY,
  holidayServerErrors,
  holidayValuesOf,
  holidaysByDay,
  toHolidayInput,
  validateHoliday,
} from './holidaysModel';
import type { Holiday } from './leaveTypes';

const UNIT = '00000000-0000-4000-8000-0000000000a1';
const PLACE = '00000000-0000-4000-8000-0000000000b1';

const ranged: Holiday = {
  id: '60000000-0000-4000-8000-000000000001',
  holiday_date: '2027-03-09',
  end_date: '2027-03-12',
  code: 'EID_AL_FITR',
  name_ar: 'عيد الفطر',
  name_en: 'Eid al-Fitr',
  description: 'أربعة أيام',
  status: 'PROPOSED',
  applies_to: 'CHOSEN',
  work_location_ids: [PLACE],
  area_ids: [],
  org_unit_ids: [UNIT],
  extends_probation: true,
};

describe('holiday form', () => {
  it('checks what the server checks without a database', () => {
    expect(validateHoliday(EMPTY_HOLIDAY)).toEqual({
      holiday_date: 'leave:form.required',
      code: 'leave:form.required',
      name_ar: 'leave:form.required',
      name_en: 'leave:form.required',
    });
    const base = { ...EMPTY_HOLIDAY, holiday_date: '2027-03-09', code: 'EID', name_ar: 'عيد', name_en: 'Eid' };
    expect(validateHoliday(base)).toEqual({});
    expect(validateHoliday({ ...base, end_date: '2027-03-08' })).toEqual({ end_date: 'leave:holidays.error.BEFORE_START_DATE' });
    // 60 days, first and last included, is the longest.
    expect(validateHoliday({ ...base, end_date: '2027-05-07' })).toEqual({});
    expect(validateHoliday({ ...base, end_date: '2027-05-08' })).toEqual({ end_date: 'leave:holidays.error.SPAN_TOO_LONG' });
    expect(validateHoliday({ ...base, description: 'ا'.repeat(501) })).toEqual({ description: 'leave:holidays.error.DESCRIPTION_TOO_LONG' });
    expect(validateHoliday({ ...base, applies_to: 'CHOSEN' })).toEqual({ applies_to: 'leave:holidays.error.NOTHING_CHOSEN' });
    expect(validateHoliday({ ...base, code: 'eid' })).toEqual({ code: 'leave:holidays.codeInvalid' });
  });

  it('sends the whole holiday on every edit: range and scope are never lost (q736-7)', () => {
    const values = holidayValuesOf(ranged);
    expect(toHolidayInput({ ...values, name_en: 'Eid' })).toEqual({
      holiday_date: '2027-03-09',
      end_date: '2027-03-12',
      code: 'EID_AL_FITR',
      name_ar: 'عيد الفطر',
      name_en: 'Eid',
      description: 'أربعة أيام',
      applies_to: 'CHOSEN',
      work_location_ids: [PLACE],
      area_ids: [],
      org_unit_ids: [UNIT],
      extends_probation: true,
    });
    // Confirming sends the same full body, with the status.
    expect(toHolidayInput(values, { confirm: true })).toMatchObject({ end_date: '2027-03-12', org_unit_ids: [UNIT], status: 'CONFIRMED' });
  });

  it('a one-day, whole-company holiday names no places and no last day', () => {
    const body = toHolidayInput({ ...holidayValuesOf(ranged), end_date: '', applies_to: 'COMPANY', description: '  ' });
    expect(body).not.toHaveProperty('end_date');
    expect(body).not.toHaveProperty('description');
    expect(body).toMatchObject({ applies_to: 'COMPANY', work_location_ids: [], area_ids: [], org_unit_ids: [] });
  });

  it('reads a holiday from an older server with its defaults', () => {
    const old = { id: ranged.id, holiday_date: '2026-09-23', code: 'NATIONAL_DAY', name_ar: 'اليوم الوطني', name_en: 'National Day' };
    expect(holidayValuesOf(old)).toEqual({ ...EMPTY_HOLIDAY, holiday_date: '2026-09-23', code: 'NATIONAL_DAY', name_ar: 'اليوم الوطني', name_en: 'National Day' });
  });

  it('shows each server refusal under its field', () => {
    expect(
      holidayServerErrors([
        { field: 'end_date', code: 'SPAN_TOO_LONG' },
        { field: 'applies_to', code: 'PLACES_WITH_COMPANY' },
        { field: 'org_unit_ids[2]', code: 'NOT_FOUND' },
        { field: 'area_ids', code: 'TOO_MANY' },
        { field: 'holiday_date', code: 'DUPLICATE' },
        { field: 'name_ar', code: 'INVALID_VALUE' },
        { field: 'code', code: 'INVALID_FORMAT' },
      ]),
    ).toEqual({
      end_date: 'leave:holidays.error.SPAN_TOO_LONG',
      applies_to: 'leave:holidays.error.PLACES_WITH_COMPANY',
      org_unit_ids: 'leave:holidays.error.PLACE_NOT_FOUND',
      area_ids: 'leave:holidays.error.TOO_MANY',
      holiday_date: 'leave:holidays.error.DUPLICATE',
      name_ar: 'leave:holidays.error.NAME_LENGTH',
      code: 'leave:holidays.codeInvalid',
    });
  });
});

describe('holiday days', () => {
  it('only confirmed holidays apply; a whole-company one covers every day of its range', () => {
    const company: Holiday = { ...ranged, id: 'c', status: 'CONFIRMED', applies_to: 'COMPANY', work_location_ids: [], org_unit_ids: [] };
    const chosen: Holiday = { ...ranged, id: 'p', status: 'CONFIRMED', holiday_date: '2027-03-20', end_date: '2027-03-20' };
    const { everyone, some } = holidaysByDay([ranged, company, chosen], '2027-03-10', '2027-03-31');
    expect([...everyone.keys()]).toEqual(['2027-03-10', '2027-03-11', '2027-03-12']);
    expect([...some.keys()]).toEqual(['2027-03-20']);
    expect(holidaysByDay([ranged], '2027-03-01', '2027-03-31').everyone.size).toBe(0);
  });
});

describe('approval after a recount', () => {
  it('names the balance that no longer covers the request (409 INSUFFICIENT_BALANCE)', () => {
    const failure: ApiFailure = { kind: 'error', code: 'CONFLICT', requestId: null, details: [{ field: 'request_id', code: 'INSUFFICIENT_BALANCE' }] };
    expect(refusalOf(failure, 'you')).toEqual({ key: 'approvals:decide.insufficientBalance', at: 'form' });
  });
});
