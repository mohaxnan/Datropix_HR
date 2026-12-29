import { Suspense, lazy } from 'react';
import { usePathname } from '@/app/router';
import { LoadingState } from '@/components/states';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { CorrectPayslipPage } from './CorrectPayslipPage';
import { HandoverPage } from './HandoverPage';
import { PAYROLL_PATHS, readCorrectPath, readGroupRunsPath, readHandoverPath, readPaymentsPath, readPayrollPath } from './paths';
import { PaymentsPage } from './payments/PaymentsPage';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';

const GroupRunsPage = lazy(() => import('./landing/GroupRunsPage').then((module) => ({ default: module.GroupRunsPage })));
const CreateGroupPage = lazy(() => import('./landing/CreateGroupPage').then((module) => ({ default: module.CreateGroupPage })));

/** `/payroll/runs/groups/<group>`, `/payroll/runs/new-group`, `/payroll/runs/<run>`, `…/handover`, `…/payments`, `…/payslips/<employee>` and `…/correct`: the ids come from the path. */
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
  if (paymentsRun) return <PaymentsPage runId={paymentsRun} />;
  const ids = readPayrollPath(pathname);
  if (!ids) return <NotFoundPage />;
  return ids.employeeId ? (
    <PayslipPage runId={ids.runId} employeeId={ids.employeeId} />
  ) : (
    <PayrollRunPage runId={ids.runId} />
  );
}
