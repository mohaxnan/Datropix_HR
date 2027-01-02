import { InlineMessage } from '@/components/ui/field';
import type { ApprovalRequest } from './approvalsTypes';
import { LoanPaperLink } from './requestFactsUi';
import { LEAVE_LIMITS } from './standIn';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/** The reasons the server gives that have a sentence of their own here; any other is shown in its own (English) words. */
const KNOWN: readonly string[] = ['PREPARED_THE_SETTLEMENT', 'PREPARED_THE_RUN', 'DECIDES_TWICE', 'LATER_STEP', 'CONSENT_REQUIRED', 'CONSENT_REFUSED', 'INSUFFICIENT_BALANCE', 'LEAVE_CHANGED', 'LEAVE_OVERLAPS', 'PAYROLL_LOCKED', 'SETTLED', 'LEAVE_LIMIT', 'STATEMENT_WINDOW_OPEN', 'EMPLOYEE_NOT_TOLD', 'DECISION_TOO_LATE', 'REPORTED_OVER_30_DAYS_AGO', 'REPORT_RULE_INACTIVE', 'REPORT_EMPLOYEE_INACTIVE', 'INACTIVE', 'EARLIER_MONTH_UNDECIDED', 'EARLIER_MONTH_NOT_PAID', 'CHANGED_THE_AMOUNT', 'NO_TICKET_POLICY', 'TICKET_BY_CONTRACT_OPEN', 'TOO_MANY_FAMILY_MEMBERS', 'NO_TICKET_COST'];
/** Time does not run back: nothing but rejecting remains, and the reason says so. */
const FOR_GOOD: readonly string[] = ['DECISION_TOO_LATE', 'REPORTED_OVER_30_DAYS_AGO'];

/** The step waits for the reader and he may not approve it: why, how it goes on, and what he may still do (q1092-3). */
export function ApproveRefused({ request, mayReturn, compact = false }: { request: ApprovalRequest; mayReturn: boolean; compact?: boolean }) {
  const { t } = useApprovalsTranslation();
  const refusal = request.approve_refusal;
  if (!refusal) return null;
  const code = request.request_type_code === 'leave_change' && LEAVE_LIMITS.includes(refusal.code) ? 'LEAVE_LIMIT' : refusal.code;
  const known = KNOWN.includes(code);
  const text = (
    <>
      <p className="font-medium">{t('cannotApprove.title')}</p>
      <p>
        {known ? t(`cannotApprove.why.${code}`) : <bdi lang="en">{refusal.message}</bdi>} {FOR_GOOD.includes(refusal.code) ? null : t(`cannotApprove.next.${refusal.next}`)}{' '}
        {refusal.code === 'CONSENT_REQUIRED' ? <LoanPaperLink request={request} /> : null}
      </p>
      {FOR_GOOD.includes(refusal.code) ? null : <p>{t(mayReturn ? 'cannotApprove.rejectOrReturn' : 'cannotApprove.reject')}</p>}
    </>
  );
  return compact ? <div className="max-w-80 text-xs text-muted-foreground">{text}</div> : <InlineMessage tone="info">{text}</InlineMessage>;
}
