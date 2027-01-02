import type { PayLine, Payslip, PayrollRun } from '../payrollTypes';

// The days before joining of one person, shown on lines of their own (T-0278): basic salary and allowances together.

const CODES: ReadonlySet<string> = new Set(['JOINER_DIFFERENCE_BASIC', 'JOINER_DIFFERENCE_ALLOWANCE']);
export const isJoinerDifference = ({ code, kind }: Pick<PayLine, 'code' | 'kind'>): boolean => kind === 'EARNING' && CODES.has(code);

/** The basic salary first, then the allowances as the payslip has them. */
export const joinerLines = ({ lines }: Pick<Payslip, 'lines'>): PayLine[] =>
  lines.filter(isJoinerDifference).sort((a, b) => Number(b.code === 'JOINER_DIFFERENCE_BASIC') - Number(a.code === 'JOINER_DIFFERENCE_BASIC'));

export interface JoinerSteps {
  monthly: number;
  /** What a month counts as. */
  of: number;
  days: number;
  amount: number;
}

/**
 * The calculation in figures: full monthly pay ÷ days of the month × days before joining. The server does not send the number it
 * divided by, so it is taken from the rule of the run and told only when it gives the server's own amount; null = the figures are
 * not told, only the rule.
 */
export function joinerSteps(payslip: Pick<Payslip, 'lines' | 'facts'>, run: Pick<PayrollRun, 'day_rules' | 'period_end'>): JoinerSteps | null {
  const lines = joinerLines(payslip);
  const { employment } = payslip.facts;
  const rules = run.day_rules;
  const days = lines[0]?.quantity;
  if (!employment || !rules || !days || lines.some(({ quantity, unit }) => quantity !== days || unit !== 'DAYS')) return null;
  const calendar = rules.proration === 'CALENDAR_DAYS' || (rules.proration === 'DAY_BASIS' && rules.day_basis === 'CALENDAR_DAYS');
  const of = calendar ? Number(run.period_end.slice(8)) : rules.proration === 'DAYS_BEFORE_JOINING' ? 30 : null;
  if (of === null) return null;
  const amount = lines.reduce((sum, line) => sum + line.amount, 0);
  // Each item is rounded by itself, so the sum may be off by a halala for each.
  return Math.abs((employment.monthly_wage * days) / of + amount) <= lines.length ? { monthly: employment.monthly_wage, of, days, amount } : null;
}
