import { describe, expect, it } from 'vitest';
import {
  isEmail,
  nationalAddressValues,
  qualificationValues,
  serverErrors,
  dependantValues,
  toDependant,
  toHomeCountry,
  toNationalAddress,
  toQualification,
  validateDependant,
  validateHomeCountry,
  validateNationalAddress,
  validateQualification,
} from './fileForms';

const TODAY = '2026-12-16';

describe('employee file forms', () => {
  it.each([
    ['a@b.sa', true],
    ['first.last@mail.example.com', true],
    ['a@b', false],
    ['a b@c.com', false],
    ['a@b@c.com', false],
    ['@c.com', false],
  ])('e-mail %s → %s', (value, expected) => expect(isEmail(value)).toBe(expected));

  it('takes a short address alone, in any writing, and no address at all', () => {
    const empty = nationalAddressValues(null);
    expect(validateNationalAddress(empty)).toEqual({});
    expect(toNationalAddress(empty)).toBeNull();
    const short = { ...empty, short_address: 'abcd ١٢٣٤' };
    expect(validateNationalAddress(short)).toEqual({});
    expect(toNationalAddress(short)).toMatchObject({ short_address: 'ABCD1234', city: null });
    expect(Object.keys(validateNationalAddress({ ...empty, building_no: '12', postal_code: '1234' }))).toEqual(['building_no', 'postal_code']);
  });

  it('needs the country and the address of a home abroad, or nothing', () => {
    expect(toHomeCountry({ country: '', city: ' ', address: '' })).toBeNull();
    expect(validateHomeCountry({ country: '', city: 'Cairo', address: '' })).toEqual({
      country: 'people:form.error.required',
      address: 'people:form.error.required',
    });
  });

  it('keeps a Hijri birth date as written and refuses one in the future', () => {
    const child = {
      name: 'Test Child',
      relationship: 'SON' as const,
      purposes: ['TRAVEL_TICKET' as const],
      calendar: 'HIJRI' as const,
      birth_date: '1441-01-01',
      identity_number: '',
    };
    expect(validateDependant(child, TODAY)).toEqual({});
    expect(toDependant(child).birth_date).toEqual({ gregorian: '2019-08-31', hijri: '1441-01-01', calendar_source: 'HIJRI' });
    expect(validateDependant({ ...child, calendar: 'GREGORIAN', birth_date: '2027-01-01' }, TODAY)).toEqual({
      birth_date: 'people:file.error.future',
    });
  });

  // The document may say another day than our calendar gives: an untouched date goes back as it was stored.
  it('never recomputes a birth date nobody touched', () => {
    const stored = {
      name: 'Test Child',
      relationship: 'SON' as const,
      purposes: ['TRAVEL_TICKET' as const],
      birth_date: { gregorian: '2019-09-01', hijri: '1441-01-01', calendar_source: 'HIJRI' as const },
      identity_number: null,
    };
    expect(toDependant({ ...dependantValues(stored), name: 'Other Name' }, stored).birth_date).toEqual(stored.birth_date);
    expect(toDependant({ ...dependantValues(stored), birth_date: '1441-01-02' }, stored).birth_date).toMatchObject({ hijri: '1441-01-02', gregorian: '2019-09-01' });
  });

  it('sends no end date for a degree, also when one was typed before the kind changed', () => {
    const values = { ...qualificationValues(null), level: 'BACHELOR' as const, subject: ' Law ', expires_on: '2020-01-01', obtained_on: '2021-01-01' };
    expect(validateQualification(values, TODAY)).toEqual({});
    expect(toQualification(values)).toMatchObject({ subject: 'Law', expires_on: null });
    expect(validateQualification({ ...values, level: 'PROFESSIONAL_LICENSE' }, TODAY)).toEqual({ expires_on: 'people:file.error.beforeObtained' });
  });

  it('puts a refusal of the server on its field', () => {
    const values = nationalAddressValues(null);
    expect(serverErrors([{ field: 'national_address.city', code: 'INVALID_VALUE' }, { field: 'other', code: 'X' }], values)).toEqual({
      city: 'people:form.error.invalid',
    });
  });
});
