import { describe, expect, it } from 'vitest';
import { legalEntity } from '@/test/adminFixtures';
import { emptyValues, serverFieldErrors, toInput, validate, valuesFromEntity } from './legalEntityForm';

describe('legal entity form', () => {
  it('round-trips an entity and sends null for empty optional fields', () => {
    const input = toInput(valuesFromEntity(legalEntity()));
    expect(input).toMatchObject({ name_en: 'Demo Trading Co.', unified_number: '7000000001', address_city: null });
    expect(Object.values(input)).not.toContain('');
  });

  it('requires both names', () => {
    expect(validate(emptyValues())).toMatchObject({ name_ar: 'admin:common.required', name_en: 'admin:common.required' });
  });

  it.each([
    ['unified_number', '7123', 'admin:entities.error.unified_number'],
    ['unified_number', '6000000000', 'admin:entities.error.unified_number'],
    ['cr_number', '10a', 'admin:entities.error.digits'],
    ['address_postal_code', '1234', 'admin:entities.error.postal'],
    ['address_short', 'abcd1234', 'admin:entities.error.short'],
    ['payroll_bank_sarie_id', 'rjhi', 'admin:entities.error.sarie'],
    ['cr_confirmed_on', '2026-1-1', 'admin:common.invalidFormat'],
  ] as const)('%s = %s is rejected', (field, value, message) => {
    const values = { ...valuesFromEntity(legalEntity()), [field]: value };
    expect(validate(values)[field]).toBe(message);
  });

  it('accepts valid contract values', () => {
    const values = {
      ...valuesFromEntity(legalEntity()),
      address_short: 'ABCD1234',
      address_postal_code: '12345',
      address_building_no: '1234',
      payroll_bank_sarie_id: 'RJHI',
      cr_confirmed_on: '2026-11-30',
      mhrsd_office_code: '12',
      mhrsd_sequence: '345',
    };
    expect(validate(values)).toEqual({});
  });

  it('converts Arabic-Indic and Eastern Arabic-Indic digits in code fields, not in names', () => {
    const values = {
      ...valuesFromEntity(legalEntity()),
      unified_number: '٧٠٠٠٠٠٠٠٠٣',
      address_postal_code: '۱۲۳۴۵',
      name_en: 'Branch ٣',
    };
    expect(validate(values)).toEqual({});
    expect(toInput(values)).toMatchObject({ unified_number: '7000000003', address_postal_code: '12345', name_en: 'Branch ٣' });
  });

  it('MHRSD office code and sequence go together', () => {
    const values = { ...valuesFromEntity(legalEntity()), mhrsd_sequence: '1' };
    expect(validate(values)).toEqual({ mhrsd_office_code: 'admin:entities.error.both_or_none' });
  });

  it('maps server details to fields and ignores unknown fields', () => {
    expect(
      serverFieldErrors([
        { field: 'unified_number', code: 'DUPLICATE' },
        { field: 'name_ar', code: 'EMPTY' },
        { field: 'address_city', code: 'INVALID_VALUE' },
        { field: 'payroll_iban', code: 'INVALID_VALUE' },
      ]),
    ).toEqual({
      unified_number: 'admin:entities.error.duplicate',
      name_ar: 'admin:common.required',
      address_city: 'admin:common.invalidFormat',
    });
  });
  it('carries the usual working day (1–8, default 8) and the bank establishment ID (T-0244 S8)', () => {
    expect(emptyValues().usual_daily_hours).toBe('8');
    expect(valuesFromEntity(legalEntity({ usual_daily_hours: 6, bank_establishment_id: 'EST01' }))).toMatchObject({ usual_daily_hours: '6', bank_establishment_id: 'EST01' });
    expect(toInput({ ...valuesFromEntity(legalEntity()), usual_daily_hours: '٧' })).toMatchObject({ usual_daily_hours: 7, bank_establishment_id: null });
    for (const hours of ['0', '9', '', '7.5']) {
      expect(validate({ ...valuesFromEntity(legalEntity()), usual_daily_hours: hours }).usual_daily_hours).toBe('admin:entities.error.daily_hours');
    }
    expect(validate({ ...valuesFromEntity(legalEntity()), bank_establishment_id: 'EST-01' }).bank_establishment_id).toBe('admin:entities.error.bank_establishment_id');
    expect(validate({ ...valuesFromEntity(legalEntity()), bank_establishment_id: 'a'.repeat(25) }).bank_establishment_id).toBe('admin:entities.error.bank_establishment_id');
    expect(validate({ ...valuesFromEntity(legalEntity()), bank_establishment_id: 'Est01', usual_daily_hours: '8' })).toEqual({});
    expect(serverFieldErrors([{ field: 'usual_daily_hours', code: 'OUT_OF_RANGE' }])).toEqual({ usual_daily_hours: 'admin:entities.error.daily_hours' });
  });
});
