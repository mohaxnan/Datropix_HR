import { describe, expect, it } from 'vitest';
import {
  basisPointsOf,
  durationText,
  formOf,
  minutesOfText,
  movedIds,
  outsideWindow,
  placedIds,
  readPolicyRefusal,
  shownPaths,
  toPolicyInput,
  validatePolicy,
} from './policyModel';

const blank = () => ({ ...formOf(null), name: 'Warehouse', applies_to_all: true });

describe('policy rules without React (T-0237)', () => {
  it('reads durations as hours or hours:minutes, with Arabic digits, and writes them back the same way', () => {
    expect(minutesOfText('10')).toBe(600);
    expect(minutesOfText('١٠:٣٠')).toBe(630);
    expect(minutesOfText('')).toBeNull();
    expect(minutesOfText('10:75')).toBeNaN();
    expect(durationText(630)).toBe('10:30');
    expect(durationText(600)).toBe('10');
    expect(durationText(null)).toBe('');
  });

  it('reads a multiplier to basis points: 1.75 is 17500; junk is not a number', () => {
    expect(basisPointsOf('1.75')).toBe(17_500);
    expect(basisPointsOf('٢')).toBe(20_000);
    expect(basisPointsOf('1.2.3')).toBeNaN();
  });

  it('refuses a custom rate below the legal 1.5 and above 5 before sending', () => {
    const form = { ...blank(), rate: 'CUSTOM' as const };
    expect(validatePolicy('OVERTIME', { ...form, custom: '1.25' })).toEqual({ 'overtime.money.multiplier_bp': 'policies.refused.BELOW_LEGAL_MINIMUM' });
    expect(validatePolicy('OVERTIME', { ...form, custom: '6' })).toEqual({ 'overtime.money.multiplier_bp': 'policies.refused.TOO_HIGH' });
    expect(validatePolicy('OVERTIME', { ...form, custom: '1.5' })).toEqual({});
  });

  it('asks for a way to make up for overtime, a target, and a limit when limits are on', () => {
    const form = { ...blank(), applies_to_all: false, money: false, time_off: false, limits: true };
    expect(validatePolicy('OVERTIME', form)).toEqual({
      applies_to_all: 'policies.refused.NO_TARGETS',
      overtime: 'policies.refused.NO_COMPENSATION',
      'overtime.limits': 'policies.refused.AT_LEAST_ONE',
    });
  });

  it('sends only the rules of its kind, the custom multiplier only with CUSTOM, and no limits of a reason that is not allowed', () => {
    const overtime = toPolicyInput('OVERTIME', { ...blank(), rate: 'DOUBLE', limits: true, overtime_limits: { daily_minutes: '2', weekly_minutes: '', monthly_minutes: '20:30' } }, 4);
    expect(overtime).toMatchObject({
      kind: 'OVERTIME',
      expected_version: 4,
      overtime: { money: { enabled: true, rate: 'DOUBLE', multiplier_bp: null }, limits: { daily_minutes: 120, weekly_minutes: null, monthly_minutes: 1230 } },
    });
    expect(overtime.excuse).toBeUndefined();
    const excuse = toPolicyInput('EXCUSE', { ...blank(), reasons: 'WORK_ONLY', work: { monthly_requests: '3', monthly_minutes: '', daily_minutes: '2', past_days: '0' } });
    expect(excuse.excuse).toEqual({
      kinds: ['FULL_DAY', 'LATE_ARRIVAL', 'EARLY_LEAVE', 'MID_DAY'],
      reasons: 'WORK_ONLY',
      personal: null,
      work: { monthly_requests: 3, monthly_minutes: null, daily_minutes: 120, past_days: 0 },
      whole_lateness_over_grace: false,
    });
    expect(toPolicyInput('PUNCH_CORRECTION', { ...blank(), monthly_requests: '4', submit_within_days: '' }).punch_correction).toEqual({
      monthly_requests: 4,
      submit_within_days: null,
    });
  });

  it('puts a refusal on the field it names, and the others above the fields', () => {
    const form = blank();
    expect(
      readPolicyRefusal(
        [
          { field: 'name', code: 'NAME_TAKEN' },
          { field: 'expected_version', code: 'STALE_VERSION' },
        ],
        shownPaths('OVERTIME', form),
      ),
    ).toEqual({ errors: { name: 'policies.refused.NAME_TAKEN' }, general: ['policies.refused.STALE_VERSION'] });
  });

  it('moves a policy up, down, or to where it was dropped', () => {
    expect(movedIds(['a', 'b', 'c'], 'b', -1)).toEqual(['b', 'a', 'c']);
    expect(movedIds(['a', 'b', 'c'], 'c', 1)).toBeNull();
    expect(placedIds(['a', 'b', 'c'], 'a', 2)).toEqual(['b', 'c', 'a']);
  });

  it('knows when a punch-correction window has passed', () => {
    expect(outsideWindow({ monthly_requests: null, submit_within_days: 3 }, '2026-12-10', '2026-12-13')).toBe(false);
    expect(outsideWindow({ monthly_requests: null, submit_within_days: 3 }, '2026-12-09', '2026-12-13')).toBe(true);
    expect(outsideWindow({ monthly_requests: null, submit_within_days: null }, '2026-01-01', '2026-12-13')).toBe(false);
  });
});
