import { describe, expect, it } from 'vitest';
import {
  bookedNextYearShown,
  breakdownLines,
  breakdownOf,
  lapseShown,
  linesTotal,
  tierPay,
  tiersLeftOf,
  yearEndRuleOf,
} from './balanceBreakdownModel';
import type { LeaveBalance, LeaveBalanceBreakdown } from './leaveTypes';

const BREAKDOWN: LeaveBalanceBreakdown = {
  year_start: '2026-09-15',
  year_last_day: '2027-09-14',
  opening_x100: 800,
  earned_x100: 1_368,
  taken_x100: 300,
  booked_x100: 400,
  booked_next_year_x100: 200,
  projected_year_end_x100: 2_100,
  projected_lapse_x100: 0,
};

const ANNUAL: LeaveBalance = {
  leave_type_code: 'ANNUAL',
  balance_rule: 'ACCRUAL',
  entitled_x100: 4_000,
  adjustment_x100: 0,
  used_x100: 0,
  pending_x100: 200,
  forfeited_x100: 0,
  available_x100: 1_268,
  not_counted: null,
  breakdown: BREAKDOWN,
};

describe('the balance breakdown (T-0252 S4)', () => {
  it('lists opening, earned, taken, booked and pending, signed so they add up to the available balance', () => {
    const lines = breakdownLines(BREAKDOWN, ANNUAL.pending_x100);
    expect(lines.map((line) => line.key)).toEqual(['opening', 'earned', 'taken', 'booked', 'pending']);
    expect(lines.map((line) => line.x100)).toEqual([800, 1_368, -300, -400, -200]);
    expect(linesTotal(lines)).toBe(ANNUAL.available_x100);
  });

  it('shows the lapse line only above zero, and the next-year part only when there is one', () => {
    expect(lapseShown(BREAKDOWN)).toBe(false);
    expect(lapseShown({ ...BREAKDOWN, projected_lapse_x100: 1 })).toBe(true);
    expect(bookedNextYearShown(BREAKDOWN)).toBe(true);
    expect(bookedNextYearShown({ ...BREAKDOWN, booked_next_year_x100: 0 })).toBe(false);
  });

  it('reads the breakdown of an annual balance and the tiers of a sick one only', () => {
    expect(breakdownOf(ANNUAL)).toBe(BREAKDOWN);
    expect(breakdownOf({ ...ANNUAL, breakdown: null })).toBeNull();
    expect(breakdownOf({ ...ANNUAL, balance_rule: 'NONE' })).toBeNull();
    const tiers = [{ days: 30, pay_bp: 10000, left_x100: 2_700 }];
    expect(tiersLeftOf({ ...ANNUAL, balance_rule: 'SICK_TIERS', tiers_left: tiers })).toBe(tiers);
    expect(tiersLeftOf({ ...ANNUAL, balance_rule: 'SICK_TIERS' })).toEqual([]);
    expect(tiersLeftOf({ ...ANNUAL, tiers_left: tiers })).toEqual([]);
  });

  it('words a tier pay as full, none or a percentage', () => {
    expect(tierPay(10000)).toEqual({ kind: 'full' });
    expect(tierPay(7500)).toEqual({ kind: 'part', percent: 75 });
    expect(tierPay(0)).toEqual({ kind: 'none' });
  });
});

describe('the company year-end rule from the settings (u675-3)', () => {
  it('reads the rule and, for CARRY_UP_TO, the cap', () => {
    expect(
      yearEndRuleOf([
        { key: 'leave.annual_year_end', value: 'CARRY_UP_TO' },
        { key: 'leave.annual_carry_over_max_days', value: 30 },
      ]),
    ).toEqual({ rule: 'CARRY_UP_TO', capDays: 30 });
    expect(yearEndRuleOf([{ key: 'leave.annual_year_end', value: 'CARRY_UP_TO' }])).toEqual({ rule: 'CARRY_UP_TO', capDays: null });
    expect(
      yearEndRuleOf([
        { key: 'leave.annual_year_end', value: 'RESET' },
        { key: 'leave.annual_carry_over_max_days', value: 30 },
      ]),
    ).toEqual({ rule: 'RESET', capDays: null });
  });

  it('is unknown when the row is missing or holds an unknown value', () => {
    expect(yearEndRuleOf([])).toBeNull();
    expect(yearEndRuleOf([{ key: 'leave.annual_year_end', value: 'SOMETHING_NEW' }])).toBeNull();
  });
});
