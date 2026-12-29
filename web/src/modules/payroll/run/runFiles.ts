import { PERMISSION, type Permissions } from '@/lib/permissions';
import { isNobodyToPay } from '../payGroups/PayGroupUi';
import { actionsFor } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';

/**
 * Which files of a run this reader is offered, by one rule for the run page and the list of runs. Nobody to hand a salary
 * to, and a bank file would hold no employee (u866-7); before the lock there is no bank file: the amounts may still change.
 */
export function runFilesOf(run: PayrollRun, { can }: Pick<Permissions, 'can'>) {
  const actions = isNobodyToPay(run) ? [] : actionsFor(run.status);
  return {
    summary: run.calculated_at !== null && run.status !== 'SKIPPED' && can(PERMISSION.payrollRunExport),
    handover: actions.includes('handover') && can(PERMISSION.payrollRunRead) && can(PERMISSION.payrollReportRead),
    bankFile: actions.includes('wps') && can(PERMISSION.payrollRunExport),
  };
}
