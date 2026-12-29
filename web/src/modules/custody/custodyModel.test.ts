import { describe, expect, it } from 'vitest';
import { EMPTY_ASSET_FORM, addAccessory, assetFormOf, serverFieldError, validateAsset, validateAssign, validateRequest, validateReturn, validateTransfer } from './custodyModel';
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
    expect(errors).toEqual({ asset_code: 'form.tooLong', value: 'damage.error.amount' });
  });

  it('round-trips an existing asset', () => {
    const asset = { asset_code: 'A', category: 'TOOL', name: 'Drill', serial_number: null, value: 1_234_500, note: 'n' } as Asset;
    expect(assetFormOf(asset)).toEqual({ asset_code: 'A', category: 'TOOL', type_id: '', name: 'Drill', serial_number: '', value: '12345.00', note: 'n' });
    expect(validateAsset(assetFormOf(asset)).body?.value).toBe(1_234_500);
  });
});

describe('validateAssign', () => {
  const base = { employee_id: 'e', asset_id: 'a', assigned_on: TODAY, condition: 'GOOD' as const, expected_return_on: '', accessories: [], signed_form: false, note: '' };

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

describe('the forms of the lifecycle (T-0154)', () => {
  it('an expected return is never before the hand-over', () => {
    const base = { employee_id: 'e', asset_id: 'a', assigned_on: TODAY, condition: 'GOOD' as const, accessories: ['Bag'], signed_form: false, note: '' };
    expect(validateAssign({ ...base, expected_return_on: '2026-12-01' }, TODAY).errors.expected_return_on).toBe('error.beforeAssigned');
    expect(validateAssign({ ...base, expected_return_on: '' }, TODAY).body).toMatchObject({ expected_return_on: null, accessories: ['Bag'] });
  });

  it('a transfer needs the new holder and the condition now', () => {
    const base = { to_employee_id: '', transferred_on: TODAY, condition: '' as const, accessories_missing: [], expected_return_on: '', note: '' };
    const context = { today: TODAY, assignedOn: '2026-12-01' };
    expect(validateTransfer(base, context).errors).toEqual({ to_employee_id: 'form.required', condition: 'form.required' });
    expect(validateTransfer({ ...base, transferred_on: '2026-11-30' }, context).errors.transferred_on).toBe('error.beforeAssigned');
  });

  it('a request: today or later, at most a year ahead; giving back names the item and no type', () => {
    const base = { type_id: 't', wanted_on: TODAY, expected_return_on: '', reason: ' ' };
    expect(validateRequest(base, { today: TODAY }).body).toEqual({ kind: 'ISSUE', type_id: 't', wanted_on: TODAY, expected_return_on: null, reason: null });
    expect(validateRequest({ ...base, wanted_on: '2026-12-11' }, { today: TODAY }).errors.wanted_on).toBe('error.past');
    expect(validateRequest({ ...base, wanted_on: '2028-01-01' }, { today: TODAY }).errors.wanted_on).toBe('error.tooFar');
    expect(validateRequest({ ...base, type_id: '' }, { today: TODAY, assignmentId: 'x' }).body).toEqual({ kind: 'RETURN', assignment_id: 'x', wanted_on: TODAY, reason: null });
  });

  it('an accessory is added once, with a name of at most 60 characters', () => {
    expect(addAccessory(['Bag'], '  Power   cable ')).toEqual({ list: ['Bag', 'Power cable'], error: null });
    expect(addAccessory(['Bag'], 'Bag').error).toBe('error.accessoryTwice');
    expect(addAccessory([], 'x'.repeat(61)).error).toBe('form.tooLong');
    expect(addAccessory(Array.from({ length: 20 }, (_, i) => `n${i}`), 'one more').error).toBe('error.accessoriesMany');
  });
});

describe('validateReturn', () => {
  it('keeps the return between the handover and today', () => {
    const context = { today: TODAY, assignedOn: '2026-12-01' };
    expect(validateReturn({ returned_on: '2026-11-30', condition: 'GOOD', accessories_missing: [], note: '' }, context).errors.returned_on).toBe('error.beforeAssigned');
    expect(validateReturn({ returned_on: '2026-12-13', condition: 'GOOD', accessories_missing: [], note: '' }, context).errors.returned_on).toBe('error.future');
    expect(validateReturn({ returned_on: TODAY, condition: '', accessories_missing: [], note: '' }, context).errors.condition).toBe('form.required');
    expect(validateReturn({ returned_on: TODAY, condition: 'LOST', accessories_missing: ['Charger'], note: ' gone ' }, context).body).toEqual({
      returned_on: TODAY,
      condition: 'LOST',
      accessories_missing: ['Charger'],
      note: 'gone',
    });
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
