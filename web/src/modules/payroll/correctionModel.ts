import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { PERMISSION, type Permissions } from '@/lib/permissions';
import { ENTRY_TYPES, formatHours, parseDays, parseOvertime, parseSar, sarInputValue } from './payrollModel';
import type { PayslipCorrection, PayslipCorrectionDraft, PayslipCorrectionLine, PayslipCorrectionPreview, PayslipCorrectionStart } from './payrollTypes';

/** The rules of a correction that the screen must know (backend `corrections.rs`, T-0203), without React. */

/** Store or close a correction of a locked payslip: it moves money, so the server asks for both rights (T-0244 S3, s775-1). */
export const mayCorrect = ({ can }: Pick<Permissions, 'can'>) => can(PERMISSION.payrollRunManage) && can(PERMISSION.payrollRunEditAmounts);

/** What a typed value is counted in. */
export type ValueUnit = 'DAYS' | 'MINUTES' | 'AMOUNT';

const DAYS: readonly string[] = ['ABSENCE', 'MISSING_PUNCH', 'UNPAID_LEAVE', 'WORK_DAYS_ADDED', 'WORK_DAYS_DEDUCTED'];
/** Lines that a payslip paid from the confirmed sheet takes from it: the day is corrected there (USE_SHEET). */
export const SHEET_CODES: readonly string[] = ['ABSENCE', 'UNPAID_LEAVE', 'OVERTIME', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'MISSING_PUNCH'];
/** The company's own names of entries (T-0180). */
const OWN_NAME = /^NAME_/;
const LISTED: readonly string[] = [...ENTRY_TYPES.ADDITION, ...ENTRY_TYPES.DEDUCTION].filter(
  // The loans module is the proof of an advance.
  (code) => code !== 'ADVANCE_RECOVERY',
);

interface Around {
  start: PayslipCorrectionStart;
  fromSheet: boolean;
  /** All his overtime of the month is paid by hand (T-0280 S3o): an hour typed here would be paid once more, with the salary. */
  overtimeByHand?: boolean;
}

/** What the preview says about it. Hours already paid with the salary can be corrected beside those paid by hand. */
export const allByHand = ({ overtime_by_hand, figures }: PayslipCorrectionPreview): boolean =>
  overtime_by_hand != null && !figures.lines.some((line) => line.code === 'OVERTIME' && (line.wrong_amount !== 0 || !!line.wrong_quantity));

/** What HR types for a line, or null when the line is repaired elsewhere (contract, leave, loan, penalty, rate, sheet). */
export function unitOf(code: string, { start, fromSheet, overtimeByHand }: Around): ValueUnit | null {
  if (fromSheet && SHEET_CODES.includes(code)) return null;
  if (DAYS.includes(code)) return 'DAYS';
  // What an hour is worth only the month's own data say.
  if (code === 'OVERTIME') return start === 'DATA' && !overtimeByHand ? 'MINUTES' : null;
  return code === 'LATE' || LISTED.includes(code) || OWN_NAME.test(code) ? 'AMOUNT' : null;
}

/** The lines that can be added because the payslip has none of them. */
export function addable(lines: readonly Pick<PayslipCorrectionLine, 'code'>[], around: Around): string[] {
  const there = new Set(lines.map(({ code }) => code));
  return [...DAYS, 'OVERTIME', 'LATE', ...LISTED].filter((code) => !there.has(code) && unitOf(code, around) !== null);
}

export interface TypedValue {
  code: string;
  unit: ValueUnit;
  /** Days, minutes or halalas; 0 = the line should not be there. */
  value: number;
}

const ZERO = /^0+(?:[.:]0*)?$/;

/** A typed right value; zero counts ("this should not be there"). Null: not readable or out of range. */
export function parseValue(unit: ValueUnit, input: string): number | null {
  const text = toLatinDigits(input).trim();
  if (ZERO.test(text)) return 0;
  return unit === 'DAYS' ? parseDays(text) : unit === 'MINUTES' ? parseOvertime(text) : parseSar(text);
}

/** The text a field starts with. */
export const inputOf = (unit: ValueUnit, value: number): string =>
  unit === 'DAYS' ? String(value) : unit === 'MINUTES' ? formatHours(value) : sarInputValue(value);

/** What the line says now, in the unit HR types; null = it has half a day, and only whole days can be typed. */
export const valueOf = (line: PayslipCorrectionLine, unit: ValueUnit): number | null =>
  unit === 'AMOUNT' ? line.right_amount : unit === 'DAYS' && line.right_quantity_x100 != null ? null : (line.right_quantity ?? 0);

export interface Draft {
  start: PayslipCorrectionStart;
  keep: readonly string[];
  typed: readonly TypedValue[];
}

export const EMPTY_DRAFT: Draft = { start: 'DATA', keep: [], typed: [] };

export function toBody({ start, keep, typed }: Draft): PayslipCorrectionDraft {
  return {
    start_from: start,
    keep: start === 'DATA' ? [...keep] : [],
    lines: typed.map(({ code, unit, value }) =>
      unit === 'DAYS' ? { code, days: value } : unit === 'MINUTES' ? { code, minutes: value } : { code, amount: value },
    ),
  };
}

export const withTyped = (draft: Draft, next: TypedValue): Draft => ({
  ...draft,
  keep: draft.keep.filter((code) => code !== next.code),
  typed: [...draft.typed.filter(({ code }) => code !== next.code), next],
});
export const withoutTyped = (draft: Draft, code: string): Draft => ({ ...draft, typed: draft.typed.filter((one) => one.code !== code) });
export const withKept = (draft: Draft, code: string, kept: boolean): Draft => ({
  ...draft,
  keep: [...draft.keep.filter((one) => one !== code), ...(kept ? [code] : [])],
});

/** Another start: what cannot be typed from there goes, and nothing is kept (from what was paid everything is). */
export const withStart = (draft: Draft, start: PayslipCorrectionStart): Draft => ({
  start,
  keep: [],
  typed: draft.typed.filter(({ code }) => unitOf(code, { start, fromSheet: false }) !== null),
});

export const isChangedLine = (line: PayslipCorrectionLine): boolean =>
  line.wrong_amount !== line.right_amount || line.wrong_quantity !== line.right_quantity || (line.wrong_quantity_x100 ?? null) !== (line.right_quantity_x100 ?? null);

const has = (failure: ApiFailure, ...codes: string[]) => failure.details.some(({ code }) => codes.includes(code));

/** Why nothing can be shown or saved, as a key of `fix.refused`; null: another failure. */
export function refusalOf(failure: ApiFailure | null): string | null {
  if (!failure) return null;
  if (has(failure, 'DAY_IN_SENT_RUN')) return 'DAY_IN_SENT_RUN';
  if (has(failure, 'DAY_PRICED')) return 'DAY_PRICED';
  if (has(failure, 'DAYS_BESIDE_SETTLED_DAY')) return 'DAYS_BESIDE_SETTLED_DAY';
  if (has(failure, 'MOVES_WITH_DAYS_BY_HAND')) return 'MOVES_WITH_DAYS_BY_HAND';
  const known = ['OWN_PAYSLIP', 'NOT_LOCKED', 'NOT_IN_RUN', 'NO_CONTRACT', 'FORMULA_STOPPED', 'CHANGED_DAY_UNKNOWN', 'WAGE_UNKNOWN', 'USE_SHEET', 'NO_DIFFERENCE', 'TOO_MANY', 'IN_SENT_RUN', 'LATER_CORRECTION', 'NOT_LEFT', 'NOTHING_OWED', 'PAYMENT_WAY_NOT_ALLOWED'];
  return known.find((code) => has(failure, code)) ?? (has(failure, 'CANCELLED') ? 'CLOSED' : null);
}

/** The run that a refusal names, by its month and where it stands. */
export function runInTheWay(failure: ApiFailure | null): { month: string; status: string } | null {
  for (const { field, code } of failure?.details ?? []) {
    const month = /^(?:sent|priced|settled)_month:(\d{4}-\d{2})$/.exec(field)?.[1];
    if (month) return { month, status: code };
  }
  return null;
}

/** The only days that DAYS_BESIDE_SETTLED_DAY is about (`days_off_by_hand` in corrections.rs). */
const DAYS_OFF_BY_HAND = 'WORK_DAYS_DEDUCTED';

/** The draft without what the server refused in it, so that the values can be read again (T-0286); null: nothing in it is the reason. */
export function withoutRefused(draft: Draft, failure: ApiFailure | null): Draft | null {
  const kept = (failure?.details ?? []).flatMap(({ field, code }) => (code === 'MOVES_WITH_DAYS_BY_HAND' ? [Number(/^draft\.keep\[(\d+)\]$/.exec(field)?.[1] ?? -1)] : []));
  if (kept.length > 0) return { ...draft, keep: draft.keep.filter((_, n) => !kept.includes(n)) };
  if (!failure || !has(failure, 'DAYS_BESIDE_SETTLED_DAY') || !draft.typed.some(({ code }) => code === DAYS_OFF_BY_HAND)) return null;
  return { ...draft, typed: draft.typed.filter(({ code }) => code !== DAYS_OFF_BY_HAND) };
}

/** Something of it is open although no run owes money: overtime that is paid by hand. */
export const onlyByHand = (one: Pick<PayslipCorrection, 'salary_change' | 'still_owed'>): boolean => one.still_owed === 0 && !!one.salary_change?.outside_run;

/** The other start helps with these. */
export const OTHER_START: Readonly<Record<string, PayslipCorrectionStart>> = { NOT_IN_RUN: 'PAID', NO_CONTRACT: 'PAID', FORMULA_STOPPED: 'PAID', CHANGED_DAY_UNKNOWN: 'PAID', WAGE_UNKNOWN: 'DATA' };

/** No answer, or one that does not say whether it was saved. */
export const isUnsure = (failure: ApiFailure): boolean => ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(failure.code);

/** It holds: a later correction starts from its right values. Taken back as a mistake, it never counted. */
const stands = (one: PayslipCorrection) => one.cancel_reason !== 'MISTAKE';

/** The last one that still holds: the next correction starts from its right values. */
export const standing = (all: readonly PayslipCorrection[]): PayslipCorrection | null => all.filter(stands).at(-1) ?? null;

/** What can be done by hand with a correction now, as the server decides it. */
export function waysToClose(one: PayslipCorrection, all: readonly PayslipCorrection[]): { mistake: boolean; settled: boolean } {
  if (one.cancelled_at) return { mistake: false, settled: false };
  const sent = one.settlements.some(({ run_status }) => run_status === 'REVIEWED' || run_status === 'APPROVED');
  const locked = one.settlements.some(({ run_status }) => run_status === 'LOCKED');
  const later = all.some((other) => other.run_id === one.run_id && other.employee.id === one.employee.id && other.seq > one.seq && stands(other));
  return { mistake: !sent && !locked && !later, settled: !sent && one.waits_for === 'FINAL_SETTLEMENT' && (one.still_owed > 0 || onlyByHand(one)) };
}
