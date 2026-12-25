import { describe, expect, it } from 'vitest';
import { formOf, readPolicyRefusal, shownPaths, toPolicyInput, validatePolicy } from '../policies/policyModel';
import {
  degreesText,
  fenceFormOf,
  groupFormOf,
  positionText,
  readFenceRefusal,
  readGroupRefusal,
  toFenceInput,
  toGroupInput,
  validateFence,
  validateGroup,
} from './punchPlacesModel';

describe('fence form (T-0242 W1)', () => {
  it('proposes 150 m for a new fence and reads an existing one', () => {
    expect(fenceFormOf(null)).toEqual({ latitude: '', longitude: '', radius: '150' });
    expect(fenceFormOf({ latitude: '24.713600', longitude: '46.675300', radius_m: 300 })).toEqual({ latitude: '24.713600', longitude: '46.675300', radius: '300' });
  });

  it('accepts Arabic-Indic digits, the Arabic decimal mark and a typographic minus', () => {
    expect(degreesText('٢٤٫٧١٣٦')).toBe('24.7136');
    expect(degreesText('−33.5')).toBe('-33.5');
    expect(degreesText('24,7')).toBeNull();
    expect(degreesText('abc')).toBeNull();
    expect(degreesText('Infinity')).toBeNull();
  });

  it('radius 50 and 5000 pass, 49 and 5001 do not; latitude ±90 and longitude ±180 are the bounds', () => {
    const ok = { latitude: '-90', longitude: '180', radius: '50' };
    expect(validateFence(ok)).toEqual({});
    expect(validateFence({ ...ok, radius: '5000' })).toEqual({});
    expect(validateFence({ ...ok, radius: '49' })).toEqual({ radius_m: 'punchPlaces.fence.err.radius' });
    expect(validateFence({ ...ok, radius: '5001' })).toEqual({ radius_m: 'punchPlaces.fence.err.radius' });
    expect(validateFence({ ...ok, radius: '150.5' })).toEqual({ radius_m: 'punchPlaces.fence.err.radius' });
    expect(validateFence({ latitude: '90.1', longitude: '-180.1', radius: '' })).toEqual({
      latitude: 'punchPlaces.fence.err.latitude',
      longitude: 'punchPlaces.fence.err.longitude',
      radius_m: 'punchPlaces.fence.err.required',
    });
  });

  it('builds the contract body and maps the server refusals', () => {
    expect(toFenceInput({ latitude: ' 24.7136 ', longitude: '46.6753', radius: '١٥٠' }, 4)).toEqual({ latitude: '24.7136', longitude: '46.6753', radius_m: 150, expected_version: 4 });
    expect(positionText(24.71361234)).toBe('24.713612');
    expect(readFenceRefusal([{ field: 'radius_m', code: 'OUT_OF_RANGE' }, { field: 'latitude', code: 'INVALID_VALUE' }])).toEqual({
      errors: { radius_m: 'punchPlaces.fence.err.radius', latitude: 'punchPlaces.fence.err.latitude' },
      general: null,
    });
    expect(readFenceRefusal([{ field: 'expected_version', code: 'STALE_VERSION' }]).general).toBe('punchPlaces.refused.STALE_VERSION');
  });
});

describe('location group form (T-0242 W1)', () => {
  it('one list or two; the hidden lists are sent empty', () => {
    const form = { ...groupFormOf(null), name_ar: 'الفروع', name_en: 'Branches', location_ids: ['a'], check_in_location_ids: ['b'], check_out_location_ids: ['c'] };
    expect(validateGroup(form)).toEqual({});
    expect(toGroupInput(form)).toEqual({ name_ar: 'الفروع', name_en: 'Branches', separate_in_out: false, location_ids: ['a'], check_in_location_ids: [], check_out_location_ids: [] });
    expect(toGroupInput({ ...form, separate_in_out: true }, 3)).toEqual({
      name_ar: 'الفروع',
      name_en: 'Branches',
      separate_in_out: true,
      location_ids: [],
      check_in_location_ids: ['b'],
      check_out_location_ids: ['c'],
      expected_version: 3,
    });
    expect(validateGroup({ ...form, separate_in_out: true, check_out_location_ids: [] })).toEqual({ check_out_location_ids: 'punchPlaces.groups.err.noPlace' });
    expect(validateGroup({ ...form, name_ar: ' ', name_en: 'x'.repeat(101) })).toEqual({ name_ar: 'punchPlaces.groups.err.required', name_en: 'punchPlaces.groups.err.nameLong' });
  });

  it('maps the server refusals to fields or one sentence', () => {
    expect(readGroupRefusal([{ field: 'name_en', code: 'NAME_TAKEN' }, { field: 'location_ids', code: 'UNKNOWN_ID' }]).errors).toEqual({
      name_en: 'punchPlaces.groups.err.NAME_TAKEN',
      location_ids: 'punchPlaces.groups.err.UNKNOWN_ID',
    });
    expect(readGroupRefusal([{ field: 'name_ar', code: 'TOO_MANY' }]).general).toBe('punchPlaces.groups.err.TOO_MANY_GROUPS');
    expect(readGroupRefusal([{ field: 'id', code: 'IN_USE' }]).general).toBe('punchPlaces.refused.IN_USE');
  });
});

describe('location policy form (T-0242 W1, policyModel)', () => {
  it('a new one is closed and phone-only; channels and group are checked by mode', () => {
    const form = { ...formOf(null), name: 'Field', applies_to_all: true };
    expect(form).toMatchObject({ mode: 'BLOCKED', channels: ['MOBILE'], location_group_id: '', keep_outside_position: true, is_default: false });
    expect(validatePolicy('PUNCH_LOCATION', { ...form, channels: [] })).toEqual({});
    expect(validatePolicy('PUNCH_LOCATION', { ...form, mode: 'ANYWHERE', channels: [] })).toEqual({ 'punch_location.channels': 'policies.err.channels' });
    expect(validatePolicy('PUNCH_LOCATION', { ...form, mode: 'LOCATION_GROUP' })).toEqual({ 'punch_location.location_group_id': 'policies.err.group' });
  });

  it('sends the group only with LOCATION_GROUP, channels in contract order, is_default only when marked', () => {
    const form = { ...formOf(null), name: 'Field', applies_to_all: true, mode: 'ANYWHERE' as const, channels: ['WEB' as const, 'MOBILE' as const], location_group_id: 'g' };
    const input = toPolicyInput('PUNCH_LOCATION', form);
    expect(input.punch_location).toEqual({ mode: 'ANYWHERE', channels: ['MOBILE', 'WEB'], location_group_id: null, keep_outside_position: true });
    // Unticked stays unticked on every save: the rules are replaced whole (S2: absent = keep).
    expect(toPolicyInput('PUNCH_LOCATION', { ...form, keep_outside_position: false }).punch_location).toMatchObject({ keep_outside_position: false });
    expect('is_default' in input).toBe(false);
    expect(toPolicyInput('PUNCH_LOCATION', { ...form, is_default: true }, 2)).toMatchObject({ is_default: true, expected_version: 2 });
    expect(toPolicyInput('OVERTIME', form).punch_location).toBeUndefined();
  });

  it('field-specific refusals and the new codes have sentences', () => {
    const shown = shownPaths('PUNCH_LOCATION', formOf(null));
    expect(readPolicyRefusal([{ field: 'punch_location.location_group_id', code: 'UNKNOWN_ID' }], shown).errors).toEqual({
      'punch_location.location_group_id': 'policies.refused.GROUP_UNKNOWN',
    });
    expect(readPolicyRefusal([{ field: 'is_default', code: 'DEFAULT_REQUIRED' }], shown).errors).toEqual({ is_default: 'policies.refused.DEFAULT_REQUIRED' });
    expect(readPolicyRefusal([{ field: 'id', code: 'IS_DEFAULT' }, { field: 'id', code: 'IN_USE' }], shown).general).toEqual([
      'policies.refused.IS_DEFAULT',
      'policies.refused.IN_USE',
    ]);
    expect(readPolicyRefusal([{ field: 'punch_location', code: 'REQUIRED' }], shown).general).toEqual(['policies.refused.RULES_REQUIRED']);
  });
});
