import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import type { HistoryEntry, RequestDetail } from '@/modules/approvals/approvalsTypes';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import type { PayrollRun } from './payrollTypes';
import { LineButton, RunLine } from './run/RunLine';
import { mustRecalculate } from './payrollModel';
import { usePayrollTranslation } from './usePayrollTranslation';

/**
 * How the last approval request of an open or waiting run ended (T-0185; a rejection: T-0189).
 * `unreadable`: the server does not let this person read the request, so nobody can tell him whether
 * it was returned, rejected or cancelled.
 */
export type RunReturn =
  | { kind: 'none' | 'loading' | 'unreadable' }
  | { kind: 'failed'; retry: () => void }
  | { kind: 'returned' | 'rejected'; note: string | null };

/**
 * The return or rejection that sent the run back, if that is how the request ended. Closing a returned
 * request afterwards changes nothing in the run, so a later CANCEL does not count.
 */
export function sentBackBy(history: readonly HistoryEntry[]): HistoryEntry | null {
  const last = history.findLast((entry) => entry.event !== 'CANCEL');
  return last?.event === 'RETURN' || last?.event === 'REJECT' ? last : null;
}

/** The run's last approval request as this reader may see it; `id` null = the run was never sent. */
export interface RunRequest {
  id: string | null;
  state: LoadState<RequestDetail | null>;
  reload: () => void;
}

/**
 * Where the run stands towards its approval, as far as reading the request goes (q563-3). `none`: nothing to read (a
 * draft, or a run that was never sent). `back`: sent and open again; only the request says whether it was returned or
 * rejected and with which note. `waiting`: sent, not decided. `decided`: approved or locked; the request no longer changes.
 */
export type RequestPhase = 'none' | 'back' | 'waiting' | 'decided';

export function requestPhase(run: Pick<PayrollRun, 'status' | 'approval_request_id'>): RequestPhase {
  if (!run.approval_request_id) return 'none';
  switch (run.status) {
    case 'DRAFT':
      return 'none';
    case 'CALCULATED':
      return 'back';
    case 'REVIEWED':
      return 'waiting';
    case 'APPROVED':
    case 'LOCKED':
      return 'decided';
    case 'SKIPPED':
      return 'none';
  }
}

/**
 * Reads the run's last request only while it is waiting for its approval or past it, or came back from it: its steps
 * show how far the approval is (T-0235). Read again when the phase changes, not when an approved run is locked.
 */
export function useRunRequest(run: Pick<PayrollRun, 'status' | 'approval_request_id'>): RunRequest {
  const client = useApiClient();
  const phase = requestPhase(run);
  const id = phase === 'none' ? null : run.approval_request_id;
  const { state, reload } = useApiLoad<RequestDetail | null>(
    () => (id ? approvalsApi.getRequest(client, id) : Promise.resolve({ data: null, response: new Response() })),
    [client, id, phase],
  );
  return { id, state, reload };
}

/** The answer matters only for a run that is open again, or still waiting. */
export function runReturnOf(run: Pick<PayrollRun, 'status'>, { id: requestId, state, reload }: RunRequest): RunReturn {
  const id = run.status === 'CALCULATED' || run.status === 'REVIEWED' ? requestId : null;
  if (!id) return { kind: 'none' };
  if (state.status === 'loading') return { kind: 'loading' };
  if (state.status === 'failed') {
    const unreadable = state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND';
    return unreadable ? { kind: 'unreadable' } : { kind: 'failed', retry: reload };
  }
  // The answer of the request before this one, for the moment until the new one is read.
  if (!state.data || state.data.request.id !== id) return { kind: 'loading' };
  const entry = sentBackBy(state.data.history);
  return entry ? { kind: entry.event === 'REJECT' ? 'rejected' : 'returned', note: entry.comment?.trim() || null } : { kind: 'none' };
}

/**
 * Calculated again after it was last sent: the next step is to send it, not to calculate. The run can only be
 * calculated after sending once it came back, so the two times tell it also to who may not read the request.
 */
export function recalculatedSince(run: Pick<PayrollRun, 'status' | 'calculated_at' | 'reviewed_at' | 'needs_recalculation' | 'recalculation'>): boolean {
  if (run.status !== 'CALCULATED' || mustRecalculate(run) || !run.calculated_at || !run.reviewed_at) return false;
  return Date.parse(run.calculated_at) > Date.parse(run.reviewed_at);
}

/** On the page: that the run came back, and the way to the approver's note and the next steps. */
export function ReturnLine({ run, returned, onDetails }: { run: PayrollRun; returned: RunReturn; onDetails: () => void }) {
  const { t } = usePayrollTranslation();
  if (returned.kind === 'failed') {
    return (
      <RunLine tone="warning" actions={<LineButton onClick={returned.retry}>{t('approval.retry')}</LineButton>}>
        {t('returned.failed')}
      </RunLine>
    );
  }
  const unreadable = returned.kind === 'unreadable' && run.status === 'CALCULATED';
  if (!unreadable && returned.kind !== 'returned' && returned.kind !== 'rejected') return null;
  const title = t(unreadable ? 'runPage.line.reopened' : returned.kind === 'rejected' ? 'returned.rejectedTitle' : 'returned.title');
  return (
    <RunLine
      tone="warning"
      actions={
        <LineButton dialog about={t('runPage.line.returned')} onClick={onDetails}>
          {t('runPage.line.details')}
        </LineButton>
      }
    >
      {title}
    </RunLine>
  );
}

/**
 * In its panel: the run came back (returned or rejected), the approver's note, and what to do now. Without the
 * right to read the request it says only what the run itself shows: it was sent before and is open again.
 */
export function ReturnNotice({ run, returned, mayManage }: { run: PayrollRun; returned: RunReturn; mayManage: boolean }) {
  const { t } = usePayrollTranslation();
  const open = run.status === 'CALCULATED';
  const recalculated = recalculatedSince(run);
  if (returned.kind === 'unreadable' && open) {
    return (
      <InlineMessage tone="warning" role="status">
        <p>{t('returned.reopened')}</p>
        {mayManage ? <p className="mt-1">{t(recalculated ? 'returned.stepsSend' : 'returned.stepsOpen')}</p> : null}
      </InlineMessage>
    );
  }
  if (returned.kind !== 'returned' && returned.kind !== 'rejected') return null;
  const rejected = returned.kind === 'rejected';
  // Not open yet: calculating opens a returned run; a rejected one is opened by the server only.
  const steps: ReactNode = mayManage
    ? t(recalculated ? 'returned.stepsSend' : open ? 'returned.stepsOpen' : rejected ? 'returned.stepsOpening' : 'returned.stepsStuck')
    : t(recalculated ? 'returned.waitForSend' : 'returned.waitForHr');
  return (
    <InlineMessage tone="warning" role="status">
      <p className="font-semibold">{t(rejected ? 'returned.rejectedTitle' : 'returned.title')}</p>
      {returned.note ? (
        <>
          <p className="mt-2 text-xs">{t('returned.note')}</p>
          <blockquote className="mt-1 border-s-2 border-warning-border ps-3 break-words whitespace-pre-line">{returned.note}</blockquote>
        </>
      ) : (
        <p className="mt-1">{t('returned.noNote')}</p>
      )}
      <p className="mt-2">{steps}</p>
      {run.approval_request_id ? (
        <p className="mt-2">
          <Link href={APPROVALS_PATHS.request(run.approval_request_id)} className="font-medium underline underline-offset-4">
            {t(rejected ? 'returned.openRejected' : 'returned.openRequest')}
          </Link>
        </p>
      ) : null}
    </InlineMessage>
  );
}
