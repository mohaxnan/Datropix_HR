import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useRunRights } from '../groupRights';
import { isNobodyToPay } from '../payGroups/PayGroupUi';
import { actionsFor } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';

/**
 * Which files of a run this reader is offered, by one rule for the run page and the list of runs. Nobody to hand a salary
 * to, and a bank file would hold no employee (u866-7); before the lock there is no bank file: the amounts may still change.
 * The handover sheet and the payroll report are made of the reports of the company: a role in the group does not open them.
 */
export function useRunFiles(run: PayrollRun) {
  const { can } = usePermissions();
  const may = useRunRights(run);
  const actions = isNobodyToPay(run) ? [] : actionsFor(run.status);
  const reports = can(PERMISSION.payrollRunRead) && can(PERMISSION.payrollReportRead);
  return {
    summary: run.calculated_at !== null && run.status !== 'SKIPPED' && may('EXPORT'),
    handover: actions.includes('handover') && reports,
    bankFile: actions.includes('wps') && may('EXPORT'),
    report: run.calculated_at !== null && reports,
  };
}
