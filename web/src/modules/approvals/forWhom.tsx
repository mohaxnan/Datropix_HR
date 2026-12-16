import { usePersonLabel } from './approvalsUi';
import type { ApprovalRequest, EmployeeRef } from './approvalsTypes';
import { useApprovalsTranslation } from './useApprovalsTranslation';

type About = Pick<ApprovalRequest, 'request_type_code' | 'requester' | 'subject'>;

/**
 * The employee a request was sent for by somebody else; null when he sent it himself (T-0194). Compares the
 * two employees: `subject_ref` is an employee id and the requester a membership id, so those always differ.
 * A payroll run is about no one person: its `subject` is whoever sent it.
 */
export function sentFor(request: About): EmployeeRef | null {
  const { subject, requester } = request;
  if (!subject || request.request_type_code === 'payroll_run') return null;
  return subject.id === requester?.id ? null : subject;
}

/** His name and employee number, or null. */
export function useSentForName() {
  const person = usePersonLabel();
  return (request: About): string | null => {
    const employee = sentFor(request);
    return employee ? person(employee) : null;
  };
}

/** "Request is for: name · number" (inbox, decision dialog, my requests); nothing for one's own request. */
export function SentForLine({ request, className }: { request: About; className?: string }) {
  const { t } = useApprovalsTranslation();
  const name = useSentForName()(request);
  if (!name) return null;
  return (
    <span className={className ?? 'block text-sm font-medium text-foreground'}>
      {t('detail.subject')}: {name}
    </span>
  );
}
