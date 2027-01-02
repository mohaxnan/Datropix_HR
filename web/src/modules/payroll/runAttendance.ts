import type { ApiClient } from '@datropix/api-client';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi } from '@/lib/apiResult';
import { outsideOvertime } from './overtimeHours';
import { payrollApi } from './payrollApi';
import type { PayrollRun, Payslip, RunAttendance } from './payrollTypes';

// Where a run takes attendance from, and the refusals that come with it (T-0149 part 4b).

/** 409 `run` of sending or locking that is about the attendance sheet; null for any other refusal. */
export function sheetRefusalOf(failure: ApiFailure): 'NOT_CONFIRMED' | 'CHANGED' | null {
  const has = (code: string) => failure.details.some((detail) => detail.field === 'run' && detail.code === code);
  if (has('ATTENDANCE_NOT_CONFIRMED') || unconfirmedMoved(failure)) return 'NOT_CONFIRMED';
  return has('ATTENDANCE_CHANGED') ? 'CHANGED' : null;
}

/** 409 `accept_unconfirmed` of calculating or sending: the people of the open sheets are others than those who were agreed to (T-0288). */
export const unconfirmedMoved = (failure: ApiFailure): boolean => failure.details.some(({ field, code }) => field === 'accept_unconfirmed' && code === 'CHANGED');

/** An earlier month of the group with a confirmed sheet and no run: it is paid or skipped before this run can be sent (`unpaid_month:YYYY-MM`). */
export function unpaidMonthOf(failure: ApiFailure): string | null {
  for (const { field } of failure.details) {
    const month = /^unpaid_month:(\d{4}-\d{2})$/.exec(field)?.[1];
    if (month) return month;
  }
  return null;
}

/** Those who are paid without attendance, and whether that was agreed to for exactly them. */
export const isAccepted = ({ unconfirmed, attendance_accepted: accepted }: Pick<RunAttendance, 'unconfirmed' | 'attendance_accepted'>): boolean => !!unconfirmed && accepted?.check === unconfirmed.check;

/** 409 of sending because something may be paid twice; `CHANGED` = the accepted list is not the one of now. */
export function twiceRefusalOf(failure: ApiFailure): 'FIRST' | 'CHANGED' | null {
  const has = (field: string, code: string) => failure.details.some((detail) => detail.field === field && detail.code === code);
  if (has('accept_repeats', 'CHANGED')) return 'CHANGED';
  return has('run', 'MAY_PAY_TWICE') ? 'FIRST' : null;
}

/** Why nobody was reminded, as a text of the page; null = no answer of the server about the reminder itself. */
export function reminderRefusalOf(failure: ApiFailure): string | null {
  const known = ['REMINDED_RECENTLY', 'SHEET_CONFIRMED', 'SHEET_NOT_USED', 'NOT_OVER', 'NOBODY_TO_REMIND', 'RUN_NOT_OPEN'];
  return known.find((code) => failure.details.some((detail) => detail.code === code)) ?? null;
}

/** What is paid beside each other in one salary. Every amount is a line of the payslip; nothing is calculated here. */
export interface PaidBeside {
  code: string;
  employeeId: string;
  overtime: { sheet: number; entered: number; amount: number; /** What of these hours is paid by hand outside the run, in no amount here. */ byHand: number } | null;
  days: { count: number; amount: number } | null;
  differences: readonly { month: string; amount: number; by_hand?: number }[];
}

export function paidBeside(payslips: readonly Payslip[]): PaidBeside[] {
  return payslips
    .filter(({ warnings }) => warnings.includes('OVERTIME_TWICE') || warnings.includes('ADDED_DAYS_MAY_REPEAT'))
    .map(({ employee_code: code, employee_id: employeeId, lines, facts, warnings }) => {
      const sum = (lineCode: string) => lines.filter((line) => line.kind === 'EARNING' && line.code === lineCode);
      const added = sum('WORK_DAYS_ADDED');
      const total = (of: typeof lines) => of.reduce((all, line) => all + line.amount, 0);
      return {
        code,
        employeeId,
        overtime: warnings.includes('OVERTIME_TWICE')
          ? { sheet: facts.attendance?.overtime_minutes ?? 0, entered: facts.overtime_minutes, amount: total(sum('OVERTIME')), byHand: outsideOvertime(facts)?.amount ?? 0 }
          : null,
        days: warnings.includes('ADDED_DAYS_MAY_REPEAT') ? { count: added.reduce((all, line) => all + (line.quantity ?? 0), 0), amount: total(added) } : null,
        differences: (facts.attendance?.differences ?? []).filter(({ amount, by_hand }) => amount !== 0 || !!by_hand),
      };
    });
}

/** Who may be paid twice, and the mark of exactly this list. No mark = nobody any more. */
export interface Repeats {
  people: PaidBeside[];
  mark: string | null;
}

/**
 * The names and amounts with the mark that belongs to them. They are two reads, and somebody may calculate the
 * run between them: the mark must be the same before and after, else both are read again. Null = not readable.
 */
export async function readRepeats(
  client: ApiClient,
  runId: string,
  readPayslips: () => Promise<{ ok: true; data: { payslips: Payslip[] } } | { ok: false; failure: ApiFailure }>,
): Promise<Repeats | null> {
  const markNow = () => callApi(() => payrollApi.attendance(client, runId));
  for (let attempt = 0; attempt < 3; attempt += 1) {
    const before = await markNow();
    if (!before.ok) return null;
    const mark = before.data.repeats_check;
    if (mark === null) return { people: [], mark };
    const payslips = await readPayslips();
    if (!payslips.ok) return null;
    const after = await markNow();
    if (!after.ok) return null;
    const people = paidBeside(payslips.data.payslips);
    if (after.data.repeats_check === mark && people.length > 0) return { people, mark };
  }
  return null;
}

export interface LoadedRunAttendance {
  state: LoadState<RunAttendance>;
  /** Reads it again without clearing the screen; null = it could not be read. */
  refresh: () => Promise<RunAttendance | null>;
}

/** Read again when the run moves: calculated, sent, locked, or marked as out of date. */
export function useRunAttendance({ id, status, calculated_at, needs_recalculation }: PayrollRun): LoadedRunAttendance {
  const client = useApiClient();
  const [state, setState] = useState<LoadState<RunAttendance>>({ status: 'loading' });
  const turn = useRef(0);
  const refresh = useCallback(async () => {
    turn.current += 1;
    const mine = turn.current;
    const outcome = await callApi(() => payrollApi.attendance(client, id));
    if (mine === turn.current) setState(outcome.ok ? { status: 'ready', data: outcome.data } : { status: 'failed', failure: outcome.failure });
    return outcome.ok ? outcome.data : null;
  }, [client, id]);
  useEffect(() => {
    void refresh();
    return () => {
      turn.current += 1;
    };
  }, [refresh, status, calculated_at, needs_recalculation]);
  return { state, refresh };
}

/** What the sheet pays by itself, for the form that adds overtime; null = not read, or nothing from a sheet. */
export function useSheetOvertime(runId: string | null): ReadonlyMap<string, number> | null {
  const client = useApiClient();
  const [read, setRead] = useState<{ runId: string; minutes: ReadonlyMap<string, number> } | null>(null);
  useEffect(() => {
    if (!runId) return;
    let active = true;
    void callApi(() => payrollApi.attendance(client, runId)).then((outcome) => {
      // Without it the form still works: sending the run stops overtime that may be paid twice.
      if (!active || !outcome.ok || outcome.data.source !== 'CONFIRMED_SHEET') return;
      setRead({ runId, minutes: new Map(outcome.data.overtime.map(({ employee, accepted_minutes }) => [employee.id, accepted_minutes])) });
    });
    return () => {
      active = false;
    };
  }, [client, runId]);
  return read && read.runId === runId ? read.minutes : null;
}
