import { ClockIcon, TriangleAlertIcon } from 'lucide-react';
import { Badge } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import type { ReviewRow } from './reviewsApi';

/** What is due on one row: the probation end (and which period) or the contract end (and which term). */
export function useSubjectLabel() {
  const { t } = usePeopleTranslation();
  return (row: Pick<ReviewRow, 'subject' | 'stage' | 'renewal_no'>) =>
    row.subject === 'PROBATION_END'
      ? row.stage === 0
        ? t('review.subject.PROBATION_END')
        : t('review.subject.probationPeriod', { n: row.stage + 1 })
      : row.renewal_no === 0
        ? t('review.subject.CONTRACT_END')
        : t('review.subject.contractRenewal', { n: row.renewal_no });
}

/** Late = danger, today or ahead = warning; icon shape + words, never colour alone. */
export function DueBadge({ daysLeft }: { daysLeft: number }) {
  const { t } = usePeopleTranslation();
  if (daysLeft < 0) {
    return (
      <Badge tone="danger" icon={TriangleAlertIcon}>
        {t('review.due.late', { count: -daysLeft })}
      </Badge>
    );
  }
  return (
    <Badge tone="warning" icon={ClockIcon}>
      {daysLeft === 0 ? t('review.due.today') : t('review.due.in', { count: daysLeft })}
    </Badge>
  );
}
