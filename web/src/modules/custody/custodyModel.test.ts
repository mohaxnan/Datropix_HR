import { describe, expect, it } from 'vitest';
import { EMPTY_ASSET_FORM, assetFormOf, serverFieldError, validateAsset, validateAssign, validateReturn } from './custodyModel';
import type { Asset } from './custodyTypes';

const TODAY = '2026-12-12';

describe('validateAsset', () => {
  it('requires code, category and name', () => {
    const { errors, body } = validateAsset(EMPTY_ASSET_FORM);
    expect(body).toBeNull();
    expect(errors).toEqual({ asset_code: 'form.required', category: 'form.required', name: 'form.required' });
  });

  it('builds the body with the value in halalas and empty optionals as null', () => {
    const { body } = validateAsset({ ...EMPTY_ASSET_FORM, asset_code: ' IT-1 ', category: 'PHONE', name: 'Phone', value: '١٬٢٥٠٫٥' });
    expect(body).toEqual({ asset_code: 'IT-1', category: 'PHONE', name: 'Phone', serial_number: null, value: 125_050, note: null });
  });

  it('rejects a bad value and too-long text', () => {
    const { errors } = validateAsset({ ...EMPTY_ASSET_FORM, asset_code: 'x'.repeat(41), category: 'KEY', name: 'Key', value: 'abc' });
    expect(errors).toEqual({ asset_code: 'form.tooLong', value: 'form.invalid' });
  });

  it('round-trips an existing asset', () => {
    const asset = { asset_code: 'A', category: 'TOOL', name: 'Drill', serial_number: null, value: 1_234_500, note: 'n' } as Asset;
    expect(assetFormOf(asset)).toEqual({ asset_code: 'A', category: 'TOOL', name: 'Drill', serial_number: '', value: '12345.00', note: 'n' });
    expect(validateAsset(assetFormOf(asset)).body?.value).toBe(1_234_500);
  });
});

describe('validateAssign', () => {
  const base = { employee_id: 'e', asset_id: 'a', assigned_on: TODAY, condition: 'GOOD' as const, signed_form: false, note: '' };

  it('accepts today and a year back, not the future or older', () => {
    expect(validateAssign(base, TODAY).body).toMatchObject({ assigned_on: TODAY, note: null, signed_form: false });
    expect(validateAssign({ ...base, assigned_on: '2025-12-12' }, TODAY).body).not.toBeNull();
    expect(validateAssign({ ...base, assigned_on: '2026-12-13' }, TODAY).errors.assigned_on).toBe('error.future');
    expect(validateAssign({ ...base, assigned_on: '2025-12-11' }, TODAY).errors.assigned_on).toBe('error.tooOld');
  });

  it('never hands over a LOST item and needs employee + asset', () => {
    const { errors } = validateAssign({ ...base, employee_id: '', asset_id: '', condition: 'LOST' }, TODAY);
    expect(errors).toEqual({ employee_id: 'form.required', asset_id: 'form.required', condition: 'form.invalid' });
  });
});

describe('validateReturn', () => {
  it('keeps the return between the handover and today', () => {
    const context = { today: TODAY, assignedOn: '2026-12-01' };
    expect(validateReturn({ returned_on: '2026-11-30', condition: 'GOOD', note: '' }, context).errors.returned_on).toBe('error.beforeAssigned');
    expect(validateReturn({ returned_on: '2026-12-13', condition: 'GOOD', note: '' }, context).errors.returned_on).toBe('error.future');
    expect(validateReturn({ returned_on: TODAY, condition: '', note: '' }, context).errors.condition).toBe('form.required');
    expect(validateReturn({ returned_on: TODAY, condition: 'LOST', note: ' gone ' }, context).body).toEqual({ returned_on: TODAY, condition: 'LOST', note: 'gone' });
  });
});

describe('serverFieldError', () => {
  it('maps the server codes', () => {
    expect(serverFieldError({ field: 'asset_code', code: 'DUPLICATE' })).toEqual({ field: 'asset_code', key: 'error.duplicateCode' });
    expect(serverFieldError({ field: 'asset_id', code: 'NOT_AVAILABLE' })).toEqual({ field: 'asset_id', key: 'error.notAvailable' });
    expect(serverFieldError({ field: 'x', code: 'WHATEVER' })).toEqual({ field: 'x', key: 'form.invalid' });
    expect(serverFieldError({ field: '', code: 'DUPLICATE' })).toBeNull();
  });
});
