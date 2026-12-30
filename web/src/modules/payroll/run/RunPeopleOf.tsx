import type { ReactNode } from 'react';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { PayrollRun } from '../payrollTypes';
import { useAllPayslips } from './payslips';
import { RunPeopleContext } from './runDirectory';

/** Names the people of a run where its table is not on the page; read only for somebody without the employee list. */
export function RunPeopleOf({ run, children }: { run: Pick<PayrollRun, 'id' | 'calculated_at'>; children: ReactNode }) {
  const named = usePermissions().can(PERMISSION.employeeRead);
  const { state } = useAllPayslips(run.id, named ? null : run.calculated_at);
  return <RunPeopleContext value={state.status === 'ready' ? state.data.people : undefined}>{children}</RunPeopleContext>;
}
