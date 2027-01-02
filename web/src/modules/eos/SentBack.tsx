import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { usePick } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { sentBackBy } from '@/modules/payroll/ReturnedRun';
import type { Settlement } from './eosTypes';
import { useEosTranslation } from './useEosTranslation';

/**
 * A settlement that was sent and came back: who refused or returned it, when and in which words (T-0290 W4). The request keeps
 * them; the settlement names its last request until it is sent again. `otherwise`: what stands here when it did not come back.
 * `approvedText`: why it is a draft although the request was approved (q1121-4).
 */
export function SentBack({ settlement: s, requestId, otherwise, approvedText = null }: { settlement: Settlement; requestId: string; otherwise: ReactNode; approvedText?: string | null }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const pick = usePick();
  const { state, reload } = useApiLoad(() => approvalsApi.getRequest(client, requestId), [client, requestId, s.status]);
  const draft = s.status === 'DRAFT';

  if (state.status === 'loading') return otherwise;
  if (state.status === 'failed') {
    const unreadable = state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND';
    if (unreadable) return draft ? <InlineMessage tone="warning">{t('sentBack.unreadable')}</InlineMessage> : otherwise;
    return (
      <InlineMessage tone="warning" role="alert">
        {t('sentBack.failed')}{' '}
        <button type="button" className="inline-flex min-h-11 items-center underline underline-offset-4" onClick={reload}>
          {t('sentBack.retry')}
        </button>
      </InlineMessage>
    );
  }
  const entry = state.data.request.id === requestId ? sentBackBy(state.data.history) : null;
  if (!entry) {
    const approved = draft && state.data.request.id === requestId && state.data.request.status === 'APPROVED';
    return approved && approvedText ? <InlineMessage tone="warning" role="status">{approvedText}</InlineMessage> : otherwise;
  }
  const kind = entry.event === 'REJECT' ? 'rejected' : 'returned';
  const who = entry.actor ? pick(entry.actor.full_name_ar, entry.actor.full_name_en) : '';
  const comment = entry.comment?.trim();
  return (
    <InlineMessage tone="warning" role="status">
      <p className="font-medium">{who ? t(`sentBack.${kind}By`, { name: who, date: dates.instant(entry.occurred_at) }) : t(`sentBack.${kind}`, { date: dates.instant(entry.occurred_at) })}</p>
      {comment ? <blockquote className="mt-1 border-s-2 border-warning-border ps-3 break-words whitespace-pre-line">{comment}</blockquote> : <p className="mt-1">{t('sentBack.noComment')}</p>}
      <p className="mt-1">
        {t(draft ? 'sentBack.next' : 'sentBack.nextReturned')}{' '}
        <Link href={APPROVALS_PATHS.request(requestId)} className="underline underline-offset-4">
          {t('detail.openRequest')}
        </Link>
      </p>
    </InlineMessage>
  );
}
