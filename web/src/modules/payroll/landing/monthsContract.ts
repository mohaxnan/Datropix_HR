import type { Schemas } from '@datropix/api-client';

// The shapes of the months page and of the log of a run (T-0280), by short names.

export type ActivityItem = Schemas['PayrollRunActivityItem'];
export type AddedPerson = Schemas['PayrollRunAddedPerson'];
export type EmployeeMonth = Schemas['PayrollEmployeeMonth'];
export type EmployeeMonths = Schemas['PayrollEmployeeMonths'];
/** How many calculated salaries of a run are in order. */
export type MonthHealth = Schemas['PayrollMonthHealth'];
