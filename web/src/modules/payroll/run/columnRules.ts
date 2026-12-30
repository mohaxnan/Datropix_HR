import type { PayrollRun } from '../payrollTypes';
import type { ColumnId } from '../tableView';

// How our calculation works out a column, sentence by sentence (T-0278 S9). Each key says what the named function of
// `backend/crates/payroll/src` does: whoever changes one of them changes the sentence too.

type DayRules = PayrollRun['day_rules'];

/** A month worked in part: `PaidPart::of` in calc.rs. An older server does not say its rule, so nothing is said. */
function partOfMonth(rules: DayRules): string[] {
  if (!rules) return [];
  if (rules.proration === 'DAYS_BEFORE_JOINING') return ['part.beforeJoining'];
  return [rules.proration === 'DAY_BASIS' && rules.day_basis === 'DAYS_30' ? 'part.thirty' : 'part.calendar'];
}

/** The sentences behind the sign of a column, as keys under `columnRule`; empty = the column has no sign. */
export function columnRule(id: ColumnId, rules: DayRules): string[] {
  switch (id) {
    // `work_days` in work_days.rs.
    case 'workDays':
      return ['workDays.count', 'workDays.added', 'workDays.partly', ...(rules?.proration === 'DAYS_BEFORE_JOINING' ? ['workDays.thirty'] : [])];
    // `fixed_lines` in calc.rs; the pay in force: `employees_for_period` in people/src/payroll.rs.
    case 'basic':
    case 'EARNING:BASIC':
      return ['basic.full', ...partOfMonth(rules), ...(rules?.joiner_difference === 'OWN_LINES' ? ['basic.ownColumn'] : []), 'basic.unpaidDays'];
    case 'EARNING:JOINER_DIFFERENCE_BASIC':
      return ['joiner.basic', ...partOfMonth(rules)];
    case 'EARNING:JOINER_DIFFERENCE_ALLOWANCE':
      return ['joiner.allowances', ...partOfMonth(rules)];
    // `calculate` in calc.rs; what a legal limit moves on: `carried_forward`.
    case 'net':
      return ['net.sum', 'net.employer', 'net.carried'];
    default:
      return [];
  }
}
