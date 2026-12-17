import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { CorrectPayslipPage } from './CorrectPayslipPage';
import { HandoverPage } from './HandoverPage';
import { readCorrectPath, readHandoverPath, readPaymentsPath, readPayrollPath } from './paths';
import { PaymentsPage } from './payments/PaymentsPage';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';

/** `/payroll/runs/<run>`, `…/handover`, `…/payments`, `…/payslips/<employee>` and `…/correct`: the ids come from the path. */
export function PayrollRoutePage() {
  const pathname = usePathname();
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
