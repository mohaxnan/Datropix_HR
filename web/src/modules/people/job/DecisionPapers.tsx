import { RecordPapers } from '@/components/attachments/RecordPapers';
import type { EmploymentEvent } from '../peopleTypes';
import { usePeopleTranslation } from '../usePeopleTranslation';
import type { EmploymentChange } from './jobApi';

/** The codes people registered: `people::papers`. A move has its papers itself; a raise, its line in the history. */
const CHANGE_PAPER = 'employment_change_paper';
const EVENT_PAPER = 'employment_event_paper';

interface Papers {
  ownerType: string;
  ownerId: string;
  count?: number;
  unusable?: number;
  /** Closed: the move was cancelled or could not be done. */
  open: boolean;
}

export const papersOfChange = (change: EmploymentChange): Papers => ({
  ownerType: CHANGE_PAPER,
  ownerId: change.id,
  count: change.file_count,
  unusable: change.unusable_file_count,
  open: change.status === 'SCHEDULED' || change.status === 'APPLIED',
});

/** A history line about a move leads to the papers of the move; a line of another kind (hiring) has none. */
export function papersOfEvent(event: EmploymentEvent): Papers | null {
  const counts = { count: event.file_count, unusable: event.unusable_file_count, open: true };
  if (event.employment_change_id) return { ownerType: CHANGE_PAPER, ownerId: event.employment_change_id, ...counts };
  if (event.event_type === 'SALARY_CHANGE' || event.event_type === 'CONTRACT_CHANGE') return { ownerType: EVENT_PAPER, ownerId: event.id, ...counts };
  return null;
}

/** The papers of a contract that was just saved: they belong to the history line this save wrote. */
export const papersOfSavedContract = (historyEventId: string): Papers => ({ ownerType: EVENT_PAPER, ownerId: historyEventId, open: true });

/**
 * The paper of a decision on somebody's job or pay (T-0208): opened by who reads employee files, added and removed by
 * who changes them, never in his own file. It can come at any time; nothing waits for it.
 */
export function DecisionPapers({
  papers,
  mayChange,
  of,
  onClosed,
}: {
  papers: Papers;
  mayChange: boolean;
  /** What was decided and from which day. */
  of: string;
  onClosed: () => void;
}) {
  const { t } = usePeopleTranslation();
  const changes = mayChange && papers.open;
  return (
    <RecordPapers
      ownerType={papers.ownerType}
      ownerId={papers.ownerId}
      count={papers.count}
      unusable={papers.unusable}
      mayOpen
      mayAdd={changes}
      mayRemove={changes}
      title={t('decision.of', { of })}
      description={`${t('decision.audience')} ${t(!papers.open ? 'decision.closed' : changes ? 'decision.changes' : 'decision.readOnly')}`}
      field={t('decision.field')}
      addLabel={t('decision.add')}
      onClosed={onClosed}
    />
  );
}
