import { useEffect, useRef } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { shortRef } from '@/modules/approvals/approvalsForms';
import type { ApprovalRequest, Decision } from '@/modules/approvals/approvalsTypes';
import { DecisionDialog } from '@/modules/approvals/RequestDialogs';
import { useApprovalsTranslation } from '@/modules/approvals/useApprovalsTranslation';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';

/** A decision that ends the request reaches the run a moment later, by a job of the server: asked for again after so many ms. */
const LATER = [0, 700, 1500, 3000];

/** The decision of whoever the run waits for, on the run page itself: the same question as on the page of the request. */
export function RunDecision({
  run,
  request,
  decision,
  onClose,
  onDecided,
  onRun,
}: {
  run: PayrollRun;
  request: ApprovalRequest;
  decision: Decision;
  onClose: () => void;
  /** Decided, or no longer waiting for him: the request is read again. */
  onDecided: () => void;
  /** The run as it is then, with what to say; null = nothing was decided here. */
  onRun: (run: PayrollRun, said: string | null) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => void (here.current = false);
  }, []);

  async function read(said: string | null, ended: boolean) {
    let now = run;
    for (const wait of ended ? LATER : [0]) {
      if (wait) await new Promise((resolve) => setTimeout(resolve, wait));
      if (!here.current) return;
      const fresh = await callApi(() => payrollApi.getRun(client, run.id));
      if (fresh.ok) now = fresh.data;
      if (now.status !== 'REVIEWED') break;
    }
    if (!here.current) return;
    onRun(now, said);
    onDecided();
    onClose();
  }

  return (
    <DecisionDialog
      request={request}
      decision={decision}
      label={shortRef(request.id)}
      onClose={onClose}
      onStale={() => void read(null, false)}
      onDecided={(next) => void read(t(`decide.decided_${decision}`), next.status !== 'IN_APPROVAL')}
    />
  );
}
