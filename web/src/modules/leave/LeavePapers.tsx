import { CircleAlertIcon, ClockIcon, type LucideIcon, PaperclipIcon } from 'lucide-react';
import { useState } from 'react';
import { AttachmentsDialog } from '@/components/attachments/AttachmentsDialog';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge } from '@/modules/approvals/approvalsUi';
import { leaveApi } from './leaveApi';
import { paperOpen } from './leaveModel';
import type { LeavePaper, LeaveRequest } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

/** The code leave registered for the papers of its requests: `leave::paper::PAPER_OWNER_TYPE`. */
export const LEAVE_PAPER_OWNER_TYPE = 'leave_request_paper';

const LOOK: Record<LeavePaper, { tone: 'success' | 'info' | 'warning'; icon: LucideIcon }> = {
  ATTACHED: { tone: 'success', icon: PaperclipIcon },
  BEING_CHECKED: { tone: 'info', icon: ClockIcon },
  UNUSABLE: { tone: 'warning', icon: CircleAlertIcon },
};

/** THAT a paper is there, for everybody who sees the request. Its name and content are for fewer people. */
export function LeavePaperBadge({ paper }: { paper: LeavePaper }) {
  const { t } = useLeaveTranslation();
  const look = LOOK[paper] ?? LOOK.ATTACHED;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`paper.state.${paper}`)}
    </Badge>
  );
}

/**
 * The paper of a leave request (T-0208): the badge, and for the employee himself and for HR
 * (`leave.paper.open`) the way to the files. `name` says which leave it is, for a screen reader.
 */
export function LeavePaperCell({
  request,
  name,
  me,
  onChanged,
}: {
  request: LeaveRequest;
  name: string;
  /** The employee who is signed in; null while it is not known. Asked once for a whole list. */
  me: string | null;
  onChanged: (request: LeaveRequest) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const hr = usePermissions().can(PERMISSION.leavePaperOpen);
  const own = me !== null && me === request.employee_id;
  const [open, setOpen] = useState(false);
  const changeable = paperOpen(request);
  // Nobody takes a paper out of his own leave, HR neither.
  const removes = hr && !own;
  const offered = (own || hr) && (!!request.paper || changeable);

  async function close() {
    setOpen(false);
    const outcome = await callApi(() => leaveApi.getRequest(client, request.id));
    if (outcome.ok) onChanged(outcome.data);
  }

  if (!request.paper && !offered) return null;
  return (
    <div className="flex flex-wrap items-center gap-2">
      {request.paper ? <LeavePaperBadge paper={request.paper} /> : null}
      {offered ? (
        <Button type="button" size="sm" variant={request.paper ? 'outline' : 'ghost'} className="max-sm:h-11" onClick={() => setOpen(true)}>
          <PaperclipIcon aria-hidden="true" />
          {t(request.paper ? 'paper.show' : 'paper.add')} <span className="sr-only">{name}</span>
        </Button>
      ) : null}
      {open ? (
        <AttachmentsDialog
          ownerType={LEAVE_PAPER_OWNER_TYPE}
          ownerId={request.id}
          title={t('paper.title', { name })}
          description={`${t(own ? 'paper.audienceMine' : 'paper.audience')} ${t(!changeable ? 'paper.closed' : removes ? 'paper.hrRemoves' : 'paper.addOnly')}`}
          field={t('paper.field')}
          readOnly={!changeable}
          removal={changeable && removes ? 'server' : 'none'}
          mayCheckAgain
          onClose={() => void close()}
        />
      ) : null}
    </div>
  );
}
