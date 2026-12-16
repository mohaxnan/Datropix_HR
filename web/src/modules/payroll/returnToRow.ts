import { useEffect, useRef } from 'react';

/** The payslip that was open last, until its run shows its table again. Kept in memory only. */
let left: { runId: string; employeeId: string } | null = null;

/** On a payslip: remembers whose it is, so that the link back and the browser's Back both find his row. */
export function useLeftPayslip(runId: string, employeeId: string): void {
  useEffect(() => {
    left = { runId, employeeId };
  }, [runId, employeeId]);
}

/** Before a link to the run that is about one person: the table opens at his row (T-0202). */
export function leaveForRow(runId: string, employeeId: string): void {
  left = { runId, employeeId };
}

/** On the run's table: once its rows are there (`ready`), back to the row that was left. */
export function useReturnToRow(runId: string, ready: boolean) {
  const tableRef = useRef<HTMLTableElement>(null);
  useEffect(() => {
    if (!ready) return;
    const employeeId = left?.runId === runId ? left.employeeId : null;
    left = null;
    if (!employeeId) return;
    const row = [...(tableRef.current?.rows ?? [])].find((one) => one.dataset.employee === employeeId);
    row?.scrollIntoView({ block: 'center' });
    // His name, not the tick box before it.
    row?.querySelector<HTMLElement>('th a, th button')?.focus({ preventScroll: true });
  }, [runId, ready]);
  return tableRef;
}
