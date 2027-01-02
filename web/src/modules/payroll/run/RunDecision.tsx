import { InlineMessage } from '@/components/ui/field';
import { shortRef } from '@/modules/approvals/approvalsForms';
import type { ApprovalRequest, Decision } from '@/modules/approvals/approvalsTypes';
import { DecisionDialog } from '@/modules/approvals/RequestDialogs';
import { CourtNames, attendanceItems, besideNetItems, raiseItems, courtItems, paidAsSent, submittedFacts } from '../PayrollApprovalDetails';
import { CarriedSalaries } from '../payments/CarriedSalaries';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { PaidDoubt, WhichRun, paidFacts } from './PaidFacts';
import type { PaidFigures } from './paidFigures';
import { FactRows } from './SideDrawer';
import '@/modules/payroll/words/run';
import '@/modules/payroll/words/work';

/**
 * The decision of whoever the run waits for, on the run page itself: the question of the page of the request, with whom
 * the run pays and how much instead of the net of the whole run (q1098-2), and with everything else that page tells him.
 */
export function RunDecision({
  run,
  entityName,
  request,
  decision,
  paid: paidNow,
  onPaidAgain,
  onClose,
  onStale,
  onDecided,
}: {
  run: PayrollRun;
  entityName: string;
  request: ApprovalRequest;
  decision: Decision;
  /** As the page knows it: for a request that does not say it itself. */
  paid: PaidFigures;
  onPaidAgain: () => void;
  onClose: () => void;
  /** It no longer waits for him. */
  onStale: () => void;
  onDecided: (next: ApprovalRequest) => void;
}) {
  const { t } = usePayrollTranslation();
  const facts = submittedFacts(request);
  const paid = paidAsSent(facts) ?? paidNow;
  const figures = [...paidFacts(paid, t), ...attendanceItems(facts, t), ...raiseItems(facts, t), ...courtItems(facts, t), ...besideNetItems(facts, t)];
  const approves = decision === 'APPROVE';
  return (
    <DecisionDialog
      request={request}
      decision={decision}
      label={shortRef(request.id)}
      // Nobody is paid by a rejection or a return: only approving waits for the figures.
      waits={approves && (paid.state === 'checking' || paid.state === 'failed')}
      about={
        <>
          <WhichRun run={run} entityName={entityName} />
          <PaidDoubt paid={paid} failed={t(approves ? 'runPage.paid.failedApprove' : 'runPage.paid.failedOther')} onRetry={onPaidAgain} />
          {figures.length > 0 ? <FactRows facts={figures} /> : null}
          <div className="contents *:my-0">
            <CourtNames runId={run.id} wanted={!!facts.aboveHalf} />
            {facts.earlierPeople ? <CarriedSalaries run={run} readOnly /> : null}
          </div>
          {run.warning_count > 0 ? <InlineMessage tone="warning">{t('run.keptWarnings', { count: run.warning_count })}</InlineMessage> : null}
        </>
      }
      onClose={onClose}
      onStale={onStale}
      onDecided={onDecided}
    />
  );
}
