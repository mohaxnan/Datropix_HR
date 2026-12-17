import { useEffect, useState } from 'react';

/** People chosen on the payments page, until the handover sheet opens with them (T-0150). Kept in memory only. */
let left: { runId: string; employeeIds: readonly string[] } | null = null;

export function leaveHandoverPick(runId: string, employeeIds: readonly string[]): void {
  left = { runId, employeeIds };
}

/** On the sheet: the people it was opened for, once; null when it was opened for the whole run. */
export function useHandoverPick(runId: string): readonly string[] | null {
  const [picked] = useState(() => (left?.runId === runId && left.employeeIds.length > 0 ? left.employeeIds : null));
  useEffect(() => {
    left = null;
  }, []);
  return picked;
}
