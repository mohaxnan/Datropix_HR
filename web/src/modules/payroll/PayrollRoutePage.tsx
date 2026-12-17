import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { HandoverPage } from './HandoverPage';
import { readHandoverPath, readPaymentsPath, readPayrollPath } from './paths';
import { PaymentsPage } from './payments/PaymentsPage';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';

/** `/payroll/runs/<run>`, `…/handover`, `…/payments` and `…/payslips/<employee>`: the ids come from the path. */
export function PayrollRoutePage() {
  const pathname = usePathname();
  const handoverRun = readHandoverPath(pathname);
  if (handoverRun) return <HandoverPage runId={handoverRun} />;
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
