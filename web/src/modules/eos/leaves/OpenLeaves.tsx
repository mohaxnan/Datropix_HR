import { useState } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { formatDaysX100 } from '@/modules/leave/leaveModel';
import type { Settlement } from '../eosTypes';
import { useEosTranslation } from '../useEosTranslation';
import { type OpenLeave, holdsBalance, openLeavesOf } from './openLeavesModel';

/** Each open leave, or change of one: its dates and days, and what it does to the balance of the settlement. Its type is not known here. */
function OpenLeaveList({ leaves }: { leaves: readonly OpenLeave[] }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const mayRead = usePermissions().can(PERMISSION.approvalsRead);
  return (
    <ul className="flex list-disc flex-col gap-1 ps-5">
      {leaves.map(({ id, change, approval_request_id: request, start_date: from, end_date: to, days_x100: days, held_x100: held, decided }) => {
        const when = from === to ? dates.civil(from) : t('openLeaves.dates', { from: dates.civil(from), to: dates.civil(to) });
        return (
          <li key={id}>
            <span className="block font-medium">
              {t(`openLeaves.kind.${change ?? 'LEAVE'}`)}: {when}
            </span>
            <span className="block">{t(!change ? 'openLeaves.days' : days < 0 ? 'openLeaves.takes' : 'openLeaves.adds', { n: formatDaysX100(Math.abs(days)) })}</span>
            <span className="block">{held > 0 ? t('openLeaves.held', { n: formatDaysX100(held) }) : t('openLeaves.notHeld')}</span>
            {decided ? <span className="block">{t('openLeaves.decided')}</span> : null}
            {request && mayRead ? (
              <Link href={APPROVALS_PATHS.request(request)} className="inline-flex items-center font-medium underline underline-offset-4 max-sm:min-h-11">
                {t('openLeaves.open')} <span className="sr-only">{when}</span>
              </Link>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}

/** Under the warning on the settlement: which leaves are open, and what can still become of them. */
export function OpenLeavesNote({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const leaves = openLeavesOf(s);
  if (leaves.length === 0) return null;
  return (
    <div className="flex flex-col gap-1">
      <OpenLeaveList leaves={leaves} />
      <span>{t(`openLeaves.next.${s.status !== 'DRAFT' ? 'SENT' : holdsBalance(leaves) ? 'HOLDS' : 'DRAFT'}`)}</span>
    </div>
  );
}

/**
 * The last word before sending. A leave that is still open is named, because once the settlement is sent it can only be refused. One that
 * makes the paid balance lower has to be decided first: then there is nothing to send here.
 */
export function SendDialog({ leaves, late, onClose, onSend }: { leaves: readonly OpenLeave[]; /** The last try was refused because of one that had not been shown. */ late: boolean; onClose: () => void; onSend: (seen: string[]) => void }) {
  const { t } = useEosTranslation();
  // What was on the screen when the dialog opened is what he confirms, whatever is read behind it.
  const [shown] = useState(leaves);
  const held = holdsBalance(shown);
  return (
    <FormDialog
      title={t('detail.sendTitle')}
      description={held ? undefined : t('detail.sendHint')}
      saving={false}
      failure={null}
      hasErrors={false}
      onClose={onClose}
      onSubmit={() => {
        if (!held) onSend(shown.map(({ id }) => id));
        return false;
      }}
      hideSubmit={held}
      dismissLabel={held ? t('openLeaves.send.close') : undefined}
      submitLabel={t(shown.length > 0 ? 'openLeaves.send.confirm' : 'detail.sendConfirm')}
    >
      {shown.length > 0 ? (
        <section aria-label={t('openLeaves.send.title')} className="flex flex-col gap-2 text-sm">
          {late ? (
            <InlineMessage tone="warning" role="alert">
              {t('openLeaves.send.late')}
            </InlineMessage>
          ) : null}
          <h3 className="font-semibold">{t('openLeaves.send.title')}</h3>
          <p>{t(held ? 'openLeaves.next.HOLDS' : 'openLeaves.send.hint')}</p>
          <OpenLeaveList leaves={shown} />
        </section>
      ) : null}
    </FormDialog>
  );
}
