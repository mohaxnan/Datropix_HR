import { useCallback, useEffect, useRef, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi } from '@/lib/apiResult';
import { payrollApi } from './payrollApi';
import type { PayrollRun, Payslip, RunAttendance } from './payrollTypes';

// Where a run takes attendance from, and the refusals that come with it (T-0149 part 4b).

/** 409 `run` of sending or locking that is about the attendance sheet; null for any other refusal. */
export function sheetRefusalOf(failure: ApiFailure): 'NOT_CONFIRMED' | 'CHANGED' | null {
  const has = (code: string) => failure.details.some((detail) => detail.field === 'run' && detail.code === code);
  if (has('ATTENDANCE_NOT_CONFIRMED')) return 'NOT_CONFIRMED';
  return has('ATTENDANCE_CHANGED') ? 'CHANGED' : null;
}

/** Employee codes of 409 `run: MAY_PAY_TWICE`, each once in the order of the server; null for any other refusal. */
export function twiceOf(failure: ApiFailure): string[] | null {
  if (!failure.details.some((detail) => detail.field === 'run' && detail.code === 'MAY_PAY_TWICE')) return null;
  const people = failure.details.flatMap(({ field }) => (field.startsWith('employee:') ? [field.slice('employee:'.length)] : []));
  return [...new Set(people)];
}

/** What is paid beside each other in one salary. Every amount is a line of the payslip; nothing is calculated here. */
export interface PaidBeside {
  code: string;
  employeeId: string;
  overtime: { sheet: number; entered: number; amount: number } | null;
  days: { count: number; amount: number } | null;
  differences: readonly { month: string; amount: number }[];
}

export function paidBeside(payslips: readonly Payslip[], codes: readonly string[]): PaidBeside[] {
  return payslips
    .filter(({ employee_code: code }) => codes.includes(code))
    .map(({ employee_code: code, employee_id: employeeId, lines, facts, warnings }) => {
      const sum = (lineCode: string) => lines.filter((line) => line.kind === 'EARNING' && line.code === lineCode);
      const added = sum('WORK_DAYS_ADDED');
      const total = (of: typeof lines) => of.reduce((all, line) => all + line.amount, 0);
      return {
        code,
        employeeId,
        overtime: warnings.includes('OVERTIME_TWICE')
          ? { sheet: facts.attendance?.overtime_minutes ?? 0, entered: facts.overtime_minutes, amount: total(sum('OVERTIME')) }
          : null,
        days: warnings.includes('ADDED_DAYS_MAY_REPEAT') ? { count: added.reduce((all, line) => all + (line.quantity ?? 0), 0), amount: total(added) } : null,
        differences: (facts.attendance?.differences ?? []).filter(({ amount }) => amount !== 0),
      };
    });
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
