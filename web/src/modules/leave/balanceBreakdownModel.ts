import type { LeaveBalance, LeaveBalanceBreakdown, LeaveTierLeft, LeaveYearEndRule } from './leaveTypes';

/**
 * T-0252 S4: the breakdown of an ACCRUAL balance for the leave year today falls in, and the sick pay tiers left.
 * The server sends the figures (hundredths of a day); the screen only words them. They add up:
 * available = opening + earned − taken − booked − pending.
 */

/** One line of the breakdown: a label key (`breakdown.*`) and the signed figure it adds to the balance. */
export interface BreakdownLine {
  key: 'opening' | 'earned' | 'taken' | 'booked' | 'pending';
  /** Signed: what the line adds to (or takes from) the available balance. */
  x100: number;
}

/** The five lines that make up the available balance, in reading order, signed as they add up. */
export function breakdownLines(breakdown: LeaveBalanceBreakdown, pendingX100: number): BreakdownLine[] {
  return [
    { key: 'opening', x100: breakdown.opening_x100 },
    { key: 'earned', x100: breakdown.earned_x100 },
    { key: 'taken', x100: -breakdown.taken_x100 },
    { key: 'booked', x100: -breakdown.booked_x100 },
    { key: 'pending', x100: -pendingX100 },
  ];
}

/** The sum of the lines; equals `available_x100` when the server's figures are whole (the test pins it). */
export function linesTotal(lines: readonly BreakdownLine[]): number {
  return lines.reduce((sum, line) => sum + line.x100, 0);
}

/** The "would lapse at year end" line is shown only when the year-end rule would take something. */
export function lapseShown(breakdown: LeaveBalanceBreakdown): boolean {
  return breakdown.projected_lapse_x100 > 0;
}

/** The part booked in the next leave year is named only when there is one. */
export function bookedNextYearShown(breakdown: LeaveBalanceBreakdown): boolean {
  return breakdown.booked_next_year_x100 > 0;
}

/** The balance has a breakdown to show (ACCRUAL, from the balance list). */
export function breakdownOf(balance: LeaveBalance): LeaveBalanceBreakdown | null {
  return balance.balance_rule === 'ACCRUAL' ? (balance.breakdown ?? null) : null;
}

/** The sick pay tiers left, or none (not a sick balance, or not from the balance list). */
export function tiersLeftOf(balance: LeaveBalance): readonly LeaveTierLeft[] {
  return balance.balance_rule === 'SICK_TIERS' ? (balance.tiers_left ?? []) : [];
}

/** How a tier's pay is worded: full pay, no pay, or a percentage of the wage (basis points / 100). */
export type TierPay = { kind: 'full' } | { kind: 'none' } | { kind: 'part'; percent: number };

export function tierPay(payBp: number): TierPay {
  if (payBp >= 10000) return { kind: 'full' };
  if (payBp <= 0) return { kind: 'none' };
  return { kind: 'part', percent: payBp / 100 };
}

/** The company's year-end rule as the settings say it (`leave.annual_year_end` + the carry cap), or null when unknown. */
export interface YearEndRuleSetting {
  rule: LeaveYearEndRule;
  capDays: number | null;
}

const RULES: readonly LeaveYearEndRule[] = ['CARRY_UP_TO', 'CARRY_ALL', 'RESET'];

/** Reads the rule from the settings rows the reader got; null when the row is missing or holds an unknown value. */
export function yearEndRuleOf(settings: ReadonlyArray<{ key: string; value: unknown }>): YearEndRuleSetting | null {
  const value = settings.find((row) => row.key === 'leave.annual_year_end')?.value;
  const rule = RULES.find((known) => known === value);
  if (!rule) return null;
  const cap = settings.find((row) => row.key === 'leave.annual_carry_over_max_days')?.value;
  return { rule, capDays: rule === 'CARRY_UP_TO' && typeof cap === 'number' && Number.isInteger(cap) ? cap : null };
}
