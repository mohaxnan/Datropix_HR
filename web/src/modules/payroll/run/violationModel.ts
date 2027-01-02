import type { Schemas } from '@datropix/api-client';

// How the amount of a violation in a run came about (T-0278): every amount is the server's, which froze the wage and the penalty when
// the violation was recorded. Nothing is calculated here.

export type PricedViolation = Pick<Schemas['Violation'], 'penalty' | 'daily_wage' | 'deduction_amount' | 'effective_amount' | 'deducted_amount'>;
export type ViolationAmount = 'dailyWage' | 'amount' | 'afterObjection' | 'deducted';

/** `taken` = the part of it in this payslip, null when it is not known; `refund` = this payslip gives it back. A penalty without money has no amounts. */
export function violationAmounts(violation: PricedViolation, taken: number | null, refund = false): Array<{ key: ViolationAmount; halalas: number }> {
  const { daily_wage: day, deduction_amount: amount, effective_amount: left, deducted_amount: deducted } = violation;
  if (amount === 0) return [];
  return [
    { key: 'dailyWage', halalas: day },
    { key: 'amount', halalas: amount },
    ...(left !== amount ? [{ key: 'afterObjection', halalas: left } as const] : []),
    // Spread over months: otherwise the amount above says it all. What is given back was taken before, also when it is the whole amount.
    ...((refund || taken !== left) && deducted > 0 ? [{ key: 'deducted', halalas: deducted } as const] : []),
  ];
}

/** The server multiplies before it rounds, so the day's wage as it is shown can lead to another amount than the penalty's. */
export function isDayRounded({ penalty, daily_wage: day, deduction_amount: amount }: PricedViolation): boolean {
  const days = penalty.kind === 'SUSPENSION' ? (penalty.suspension_days ?? 0) : (penalty.deduction_bp ?? 0) / 10_000;
  return Math.abs(day * days - amount) > 0.5;
}
