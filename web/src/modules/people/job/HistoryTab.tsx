import { HistoryIcon } from 'lucide-react';
import { useMemo } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { peopleApi } from '../peopleApi';
import type { EmploymentEvent } from '../peopleTypes';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { MovedFields } from './ChangeCard';
import { DecisionPapers, papersOfEvent } from './DecisionPapers';
import { JOB_FIELDS } from './jobForm';
import { TellPeople } from './TellPeople';
import { useJobNames } from './useJobNames';

const NO_EVENTS: EmploymentEvent[] = [];

/** The places an event moved; pay and contract changes are not spelled out here. */
function moved(event: EmploymentEvent) {
  return JOB_FIELDS.flatMap(({ field, key }) => {
    const change = event.changes.find((entry) => entry.field === key);
    return change ? [{ field, before: change.before, after: change.after }] : [];
  });
}

/** What happened in his job, from which day, and why when it was said. */
export function HistoryTab({ employeeId, mayChangePapers }: { employeeId: string; mayChangePapers: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { state, reload } = useApiLoad(() => peopleApi.listEvents(client, employeeId), [client, employeeId]);
  const events = state.status === 'ready' ? state.data.items : NO_EVENTS;
  const managers = useMemo(
    () => events.flatMap((event) => moved(event).flatMap((change) => (change.field === 'MANAGER' ? [change.before, change.after] : []))),
    [events],
  );
  const names = useJobNames(managers);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (events.length === 0) {
    return (
      <EmptyState icon={HistoryIcon} title={t('profile.history.emptyTitle')} description={t('profile.history.empty')} headingLevel={2} />
    );
  }
  return (
    <ol aria-label={t('profile.history.caption')} className="flex flex-col gap-4 border-s-2 border-border ps-4">
      {events.map((event) => {
        const changes = moved(event);
        const papers = papersOfEvent(event);
        return (
          <li key={event.id} className="flex flex-col gap-1">
            <span className="text-sm font-medium">{t(`eventType.${event.event_type}`)}</span>
            <span className="text-xs text-muted-foreground">{dates.civil(event.effective_date)}</span>
            {changes.length > 0 ? <MovedFields changes={changes} name={names.name} /> : null}
            {event.salary_change_kind ? <span className="text-sm">{t(`profile.history.kind.${event.salary_change_kind}`)}</span> : null}
            {event.past_not_paid ? (
              <span className="text-sm">
                {t('profile.history.notPaid', { from: dates.civil(event.past_not_paid.agreed_from), paid: dates.civil(event.effective_date) })} <bdi>{event.past_not_paid.reason}</bdi>
              </span>
            ) : null}
            {event.reason ? (
              <span className="text-sm">
                <span className="text-muted-foreground">{t('job.reason')}:</span> <bdi>{event.reason}</bdi>
              </span>
            ) : null}
            {papers ? (
              <DecisionPapers
                papers={papers}
                mayChange={mayChangePapers}
                of={t('decision.dated', { what: t(`eventType.${event.event_type}`), date: dates.civil(event.effective_date) })}
                onClosed={reload}
              />
            ) : null}
            {event.event_type === 'SALARY_CHANGE' && mayChangePapers ? (
              <TellPeople employeeId={employeeId} eventId={event.id} of={t('decision.dated', { what: t(`eventType.${event.event_type}`), date: dates.civil(event.effective_date) })} />
            ) : null}
          </li>
        );
      })}
    </ol>
  );
}
