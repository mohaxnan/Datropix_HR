import type { ApiFailure } from '@/lib/apiResult';
import type { RecordedDifference, Salary, SalaryChangeInput, SalaryPreview } from './salaryApi';

// A salary that starts in a month whose run is locked (T-0280 S7): what those months owe is shown first, and saved as it was shown.

/** Before the first day a change may start by itself: a closed month is in it. */
export const startsInClosedMonth = ({ on, earliest_change }: Pick<Salary, 'on' | 'earliest_change'>) => on < earliest_change;

/** What the figures were worked out for. The reason is no part of it, and neither is the kind: both may still be said. */
export const shownFor = (input: SalaryChangeInput) => JSON.stringify({ ...input, kind: null, reason: '', check: null });

/** Nothing is owed for any of the closed months, by a run or by hand. Not known while one of them was not worked out, or has days settled outside payroll. */
export const owesNothing = ({ months, not_calculated }: Pick<SalaryPreview, 'months' | 'not_calculated'>) =>
  not_calculated.length === 0 && months.every(({ items, outside_run, days_settled_outside: days }) => items.length === 0 && !outside_run && (days ?? []).length === 0);

/** One month as the preview and the saved change have it in common. */
export type OwedMonth = Pick<RecordedDifference, 'run_id' | 'month' | 'difference' | 'outside_run' | 'days_settled_outside'>;

/** Saved without an answer: the months the preview showed, of which a correction was made. */
export const recordedOf = ({ months }: Pick<SalaryPreview, 'months'>): OwedMonth[] => months.filter(({ items, outside_run }) => items.length > 0 || !!outside_run);

/** The figures are others than those that were shown. */
export const figuresChanged = ({ details }: ApiFailure) => details.some(({ field, code }) => field === 'check' && code === 'CHANGED');

/** The closed months named by a refusal, oldest first. */
export const closedMonths = ({ details }: Pick<ApiFailure, 'details'>): string[] =>
  details.flatMap(({ field }) => (field.startsWith('closed_month:') ? [field.slice('closed_month:'.length)] : [])).sort();
