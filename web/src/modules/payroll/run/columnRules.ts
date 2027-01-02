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

/**
 * With OWN_LINES the fixed items are shown as if a joiner had been there from the first day (`shown` in calc.rs), so only
 * a leaver has less than a full month there; the days before joining are what the difference columns hold.
 */
function shownToLeaver(rules: DayRules): string[] {
  if (!rules) return [];
  return [partOfMonth(rules)[0] === 'part.calendar' ? 'leaver.calendar' : 'leaver.thirty'];
}
/** With OWN_LINES the days of annual leave are in none of the fixed items (`leave_lines` in calc.rs). */
const withoutLeave = (rules: DayRules, sentence: string, there: boolean): string[] => (there && rules?.paid_leave_difference === 'OWN_LINES' ? [sentence] : []);
/** The wage of a day, as an absent day costs, so divided by at least 30 (`DayPrice::taken_off`); all of the item for who was on leave all his days of the month. */
const leaveDays = (rules: DayRules): string[] => (rules ? [rules.day_basis === 'CALENDAR_DAYS' ? 'leave.calendar' : 'leave.thirty', 'leave.whole'] : []);

/** With FROM_ITS_DAY the fixed items are shown at the last pay of the month (`salary_change_lines` in calc.rs), and the days before the change move it. */
const fromItsDay = (rules: DayRules, sentence: string, there: boolean): string[] => (there && rules?.salary_change_in_month === 'FROM_ITS_DAY' ? [sentence] : []);
const daysBefore = (rules: DayRules): string[] => (rules ? [partOfMonth(rules)[0] === 'part.calendar' ? 'change.calendar' : 'change.thirty'] : []);

const differenceOf = (rules: DayRules): string[] => partOfMonth(rules).map((part) => part.replace('part.', 'difference.'));

/** The sentences behind the sign of a column, as keys under `columnRule`; empty = the column has no sign. `allowance`: a monthly item that is not the basic pay, of a fixed amount or worked out by its formula. `inRun`: does somebody in the run have this line; a column nobody has is not pointed to. */
export function columnRule(id: ColumnId, rules: DayRules, allowance?: 'amount' | 'formula', inRun: (code: string) => boolean = () => true): string[] {
  switch (id) {
    // `work_days` in work_days.rs.
    case 'workDays':
      return ['workDays.count', 'workDays.added', 'workDays.partly', ...(rules?.proration === 'DAYS_BEFORE_JOINING' ? ['workDays.thirty'] : [])];
    // `fixed_lines` in calc.rs; the pay in force: `employees_for_period` in people/src/payroll.rs.
    // The short table has the days shown apart in this column.
    case 'basic':
      return ['basic.full', ...fromItsDay(rules, 'change.inside', true), ...partOfMonth(rules), 'basic.unpaidDays'];
    case 'EARNING:BASIC':
      return [
        'basic.full',
        ...(rules?.joiner_difference === 'OWN_LINES' ? [...(inRun('JOINER_DIFFERENCE_BASIC') ? ['basic.ownColumn'] : []), ...shownToLeaver(rules)] : partOfMonth(rules)),
        ...withoutLeave(rules, 'basic.leaveColumn', inRun('PAID_LEAVE_BASIC')),
        ...fromItsDay(rules, 'basic.changeColumn', inRun('SALARY_CHANGE_BASIC')),
        'basic.unpaidDays',
      ];
    case 'EARNING:JOINER_DIFFERENCE_BASIC':
      return ['joiner.basic', ...differenceOf(rules)];
    case 'EARNING:JOINER_DIFFERENCE_ALLOWANCE':
      return ['joiner.allowances', ...differenceOf(rules)];
    case 'EARNING:PAID_LEAVE_BASIC':
      return ['leave.basic', ...leaveDays(rules)];
    case 'EARNING:PAID_LEAVE_ALLOWANCE':
      return ['leave.allowances', ...leaveDays(rules)];
    case 'EARNING:SALARY_CHANGE_BASIC':
      return ['change.basic', ...daysBefore(rules)];
    case 'EARNING:SALARY_CHANGE_ALLOWANCE':
      return ['change.allowances', ...daysBefore(rules), 'change.formula'];
    // `late_joiners.rs`: a month whose run was locked without him.
    case 'EARNING:EARLIER_MONTH_PAY':
      return ['earlierMonth'];
    // `calculate` in calc.rs; what a legal limit moves on: `carried_forward`.
    case 'net':
      return ['net.sum', 'net.employer', 'net.carried'];
    // `RunGroupTotals.cost` in columns.rs.
    case 'cost':
      return ['cost.sum', 'cost.loans', 'cost.employee'];
    // `GosiShares` in calc.rs.
    case 'insurableWage':
      return ['insurable.wage'];
    // `entry_ways.rs`: recorded with the run, in none of its figures.
    case 'outsideRun':
      return ['outsideRun.what', 'outsideRun.handed'];
    case 'allowanceTotal':
      return ['total.allowances'];
    // The group ADDITION of `RunGroupTotals` in columns.rs; the loans paid out are among them.
    case 'additionTotal':
      return ['total.additions', 'total.payouts'];
    case 'deductionTotal':
      return ['total.deductions'];
    case 'gross':
      return ['total.gross'];
    case 'EARNING:OVERTIME':
      return ['overtime.pay'];
    // `GosiShares` in calc.rs.
    case 'employer':
      return ['insurance.employer'];
    case 'gosi':
    case 'DEDUCTION:GOSI_EMPLOYEE':
      return ['insurance.employee'];
    case 'insuranceTotal':
      return ['insurance.both'];
    default:
      // The monthly allowances follow the same function as the basic pay, unless a formula gives the amount.
      if (allowance === 'formula') return ['allowance.formula', ...fromItsDay(rules, 'allowance.changeColumn', inRun('SALARY_CHANGE_ALLOWANCE'))];
      if (!allowance) return [];
      return [
        'allowance.full',
        ...(rules?.joiner_difference === 'OWN_LINES' ? [...(inRun('JOINER_DIFFERENCE_ALLOWANCE') ? ['allowance.ownColumn'] : []), ...shownToLeaver(rules)] : partOfMonth(rules)),
        ...withoutLeave(rules, 'allowance.leaveColumn', inRun('PAID_LEAVE_ALLOWANCE')),
        ...fromItsDay(rules, 'allowance.changeColumn', inRun('SALARY_CHANGE_ALLOWANCE')),
        'basic.unpaidDays',
      ];
  }
}
