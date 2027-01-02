import { Suspense, lazy } from 'react';
import { usePathname } from '@/app/router';
import { LoadingState } from '@/components/states';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { CorrectPayslipPage } from './CorrectPayslipPage';
import { HandoverPage } from './HandoverPage';
import { PAYROLL_PATHS, readCorrectPath, readGroupRunsPath, readHandoverPath, readOutsidePaymentsPath, readPaymentsPath, readPayrollPath } from './paths';
import { OutsidePaymentsPage } from './outsidePayments/OutsidePaymentsPage';
import { PaymentsPage } from './payments/PaymentsPage';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';
import { RolesGate } from './groupRights';
import '@/modules/payroll/words/run';
import '@/modules/payroll/words/work';

const GroupRunsPage = lazy(() => import('./landing/GroupRunsPage').then((module) => ({ default: module.GroupRunsPage })));
const CreateGroupPage = lazy(() => import('./landing/CreateGroupPage').then((module) => ({ default: module.CreateGroupPage })));

/** `/payroll/runs/groups/<group>`, `/payroll/runs/new-group`, `/payroll/runs/<run>`, `…/handover`, `…/payments`, `…/outside-payments`, `…/payslips/<employee>` and `…/correct`: the ids come from the path. */
export function PayrollRoutePage() {
  const pathname = usePathname();
  const group = readGroupRunsPath(pathname);
  if (group || pathname.replace(/\/+$/, '') === PAYROLL_PATHS.newGroup) {
    return <Suspense fallback={<LoadingState />}>{group ? <GroupRunsPage key={group} groupId={group} /> : <CreateGroupPage />}</Suspense>;
  }
  const handoverRun = readHandoverPath(pathname);
  if (handoverRun) return <HandoverPage runId={handoverRun} />;
  const correct = readCorrectPath(pathname);
  if (correct) return <CorrectPayslipPage key={pathname} {...correct} />;
  const paymentsRun = readPaymentsPath(pathname);
  if (paymentsRun) return <RolesGate key={pathname}><PaymentsPage runId={paymentsRun} /></RolesGate>;
  const outsideRun = readOutsidePaymentsPath(pathname);
  if (outsideRun) return <RolesGate key={pathname}><OutsidePaymentsPage runId={outsideRun} /></RolesGate>;
  const ids = readPayrollPath(pathname);
  if (!ids) return <NotFoundPage />;
  // The page of a group asks for the role itself; a run is opened or refused by the server.
  return <RolesGate key={pathname}>{ids.employeeId ? <PayslipPage runId={ids.runId} employeeId={ids.employeeId} /> : <PayrollRunPage runId={ids.runId} />}</RolesGate>;
}
