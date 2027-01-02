import { describe, expect, it } from 'vitest';
import { syntheticIban } from '@/mocks/synthetic';
import { emptyValues, ibanChecksumOk, ibanError, idNumberError, serverFieldErrors, toInput, validate } from './employeeForm';

const TODAY = '2026-12-11';

function filled() {
  return {
    ...emptyValues(),
    employee_code: 'E2001',
    first_name_ar: 'سالم',
    family_name_ar: 'التجريبي',
    first_name_en: 'Salem',
    family_name_en: 'Altajribi',
    gender: 'MALE',
    id_number: '1000000009',
    hire_date: '2026-01-04',
    legal_entity_id: 'le-1',
  };
}

describe('Saudi ID numbers', () => {
  it('accepts a national ID of 10 digits starting with 1 and an iqama starting with 2', () => {
    expect(idNumberError('NATIONAL_ID', '1000000009')).toBeNull();
    expect(idNumberError('IQAMA', '2000000001')).toBeNull();
  });
  it('rejects the wrong prefix for the chosen type', () => {
    expect(idNumberError('NATIONAL_ID', '2000000001')).toBe('national_id_prefix');
    expect(idNumberError('IQAMA', '1000000009')).toBe('iqama_prefix');
  });
  it('rejects anything but exactly 10 digits', () => {
    expect(idNumberError('NATIONAL_ID', '100000000')).toBe('id_length');
    expect(idNumberError('NATIONAL_ID', '10000000091')).toBe('id_length');
    expect(idNumberError('NATIONAL_ID', '10000x0009')).toBe('id_length');
  });
  it('converts Arabic-Indic digits before checking', () => {
    expect(idNumberError('NATIONAL_ID', '١٠٠٠٠٠٠٠٠٩')).toBeNull();
  });
  it('takes the masked number of a read, sent back unchanged, as no typing error (T-0116 q818-1)', () => {
    expect(idNumberError('NATIONAL_ID', '******0009')).toBeNull();
    expect(idNumberError('IQAMA', '******0001')).toBeNull();
    expect(idNumberError('NATIONAL_ID', '**0009x')).toBe('id_length');
    expect(validate({ ...emptyValues(), passport_number: '****4567' }, { today: '2026-12-27' }).passport_number).toBeUndefined();
  });
});

describe('Saudi IBAN', () => {
  it('accepts SA + 22 digits with a valid checksum, spaces and lower case allowed', () => {
    const iban = syntheticIban();
    expect(iban).toMatch(/^SA[0-9]{22}$/);
    expect(ibanChecksumOk(iban)).toBe(true);
    expect(ibanError(iban.toLowerCase().replace(/(.{4})/g, '$1 '))).toBeNull();
  });
  it('rejects the wrong country, length or checksum', () => {
    expect(ibanError('AE070331234567890123456')).toBe('iban_format');
    // The masked IBAN of a read, sent back unchanged, is not a typing error (T-0116 s818-1).
    expect(ibanError('********************7519')).toBeNull();
    expect(ibanError('**7519x')).toBe('iban_format');
    expect(ibanError('SA03800000000060801016751')).toBe('iban_format');
    const iban = syntheticIban();
    const broken = iban.slice(0, -1) + (iban.endsWith('9') ? '8' : '9');
    expect(ibanError(broken)).toBe('iban_checksum');
  });
});

describe('employee form', () => {
  it('passes a complete new employee', () => {
    expect(validate(filled(), { today: TODAY })).toEqual({});
  });
  it('requires the key fields, including the ID number', () => {
    const errors = validate({ ...emptyValues(), nationality: '' }, { today: TODAY });
    expect(errors).toMatchObject({
      employee_code: 'people:form.error.required',
      first_name_ar: 'people:form.error.required',
      family_name_en: 'people:form.error.required',
      nationality: 'people:form.error.required',
      id_number: 'people:form.error.required',
      hire_date: 'people:form.error.required',
      legal_entity_id: 'people:form.error.required',
    });
  });
  it('checks mobile, nationality, passport, birth date and the iqama prefix', () => {
    const errors = validate(
      { ...filled(), id_type: 'IQAMA', mobile: '0612', nationality: 'SA', passport_number: 'A1', birth_date: '2030-01-01' },
      { today: TODAY },
    );
    expect(errors).toEqual({
      id_number: 'people:form.error.iqama_prefix',
      mobile: 'people:form.error.mobile',
      nationality: 'people:form.error.country',
      passport_number: 'people:form.error.passport',
      birth_date: 'people:form.error.birth_future',
    });
  });
  it('sends the ID as national_id or iqama_number, a compact IBAN and a Gregorian birth date', () => {
    const national = toInput({ ...filled(), iban: ` ${syntheticIban().toLowerCase()} `, birth_date: '1990-05-01', second_name_ar: '  ' });
    expect(national).toMatchObject({
      national_id: '1000000009',
      iqama_number: null,
      iban: syntheticIban(),
      second_name_ar: null,
      nationality: 'SAU',
      birth_date: { gregorian: '1990-05-01', hijri: null, calendar_source: 'GREGORIAN' },
    });
    const iqama = toInput({ ...filled(), id_type: 'IQAMA', id_number: '2000000001' });
    expect(iqama).toMatchObject({ national_id: null, iqama_number: '2000000001' });
  });
  // The form shows one number; the save replaces the record, so the other one must go along unchanged.
  it('keeps the iqama number of a person who has a national ID too', () => {
    const original = { birth_date: null, national_id: '1•••••0009', iqama_number: '2•••••0001' };
    expect(toInput({ ...filled(), id_type: 'NATIONAL_ID', id_number: '1•••••0009' }, original)).toMatchObject({ national_id: '1•••••0009', iqama_number: '2•••••0001' });
    // Somebody who changes the kind of number means the other one to go.
    expect(toInput({ ...filled(), id_type: 'IQAMA', id_number: '2000000001' }, original)).toMatchObject({ national_id: null, iqama_number: '2000000001' });
  });

  it('maps server field errors onto the form (national_id → the ID number field)', () => {
    expect(
      serverFieldErrors([
        { field: 'national_id', code: 'DUPLICATE' },
        { field: 'employee_code', code: 'DUPLICATE' },
        { field: 'unknown', code: 'X' },
      ]),
    ).toEqual({ id_number: 'people:form.error.duplicate', employee_code: 'people:form.error.duplicate' });
  });
  it('says a switched-off business unit or grade is not given to a new employee (T-0249)', () => {
    expect(
      serverFieldErrors([
        { field: 'business_unit_id', code: 'INACTIVE' },
        { field: 'grade_id', code: 'INACTIVE' },
      ]),
    ).toEqual({ business_unit_id: 'people:form.error.catalogueInactive', grade_id: 'people:form.error.catalogueInactive' });
    expect(toInput({ ...filled(), business_unit_id: 'b1' })).toMatchObject({ business_unit_id: 'b1', grade_id: null });
  });
});
