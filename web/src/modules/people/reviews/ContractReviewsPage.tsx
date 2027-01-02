import { CalendarCheckIcon, CircleAlertIcon, MessageSquareIcon, ScaleIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { ExitCasesLink } from '@/modules/eos/exit/ExitCasesLink';
import { useMyEmployee } from '@/modules/time/timeUi';
import { DecisionPapers, papersOfSavedContract } from '../job/DecisionPapers';
import { PEOPLE_PATHS } from '../paths';
import { Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { DecideDialog } from './DecideDialog';
import { OpinionDialog } from './OpinionDialog';
import { DueBadge, useSubjectLabel } from './reviewsUi';
import { type ContractDecision, type ReviewRow, reviewsApi } from './reviewsApi';
import {
  DEFAULT_CONTRACT_WINDOW,
  DEFAULT_PROBATION_WINDOW,
  REVIEW_FILTERS,
  type ReviewFilter,
  WINDOW_CHOICES,
  decisionsFor,
  endingHidden,
  filterCounts,
  filterRows,
  rowKey,
} from './reviewsModel';

/**
 * `/people/contract-reviews` (T-0211 S1): every probation end and fixed-term end to decide, late ones on top until
 * somebody decides. The system decides nothing; whoever holds the right records a decision with its reason.
 */
export function ContractReviewsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const me = useMyEmployee();
  const [withinDays, setWithinDays] = useState<number | null>(null);
  const [filter, setFilter] = useState<ReviewFilter>('ALL');
  const { state, reload, setData } = useApiLoad(() => reviewsApi.list(client, withinDays), [client, withinDays]);
  const [deciding, setDeciding] = useState<ReviewRow | null>(null);
  const [asking, setAsking] = useState<ReviewRow | null>(null);
  const [done, setDone] = useState<{ row: ReviewRow; decision: ContractDecision } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const mayWrite = can(PERMISSION.employeeWrite);
  const mayOpenExitCase = can(PERMISSION.eosExitManage);
  const myEmployee = me.state.status === 'ready' ? me.state.data.employee_id : null;

  const subtitle =
    withinDays === null
      ? t('review.subtitle', { probation: DEFAULT_PROBATION_WINDOW, contract: DEFAULT_CONTRACT_WINDOW })
      : t('review.subtitleWithin', { days: withinDays });

  return (
    <>
      <PageHeader title={t('review.title')} subtitle={subtitle} actions={<ExitCasesLink missing />} />
      <p className="mb-4 max-w-prose text-sm text-muted-foreground">{t('review.nothingAlone')}</p>
      <div className="mb-4 flex flex-wrap items-end gap-4">
        <Field label={t('review.window.label')} className="w-full sm:w-64">
          {(control) => (
            <Select
              {...control}
              name="within_days"
              value={withinDays === null ? '' : String(withinDays)}
              onChange={(event) => setWithinDays(event.target.value ? Number(event.target.value) : null)}
            >
              <option value="">{t('review.window.default', { probation: DEFAULT_PROBATION_WINDOW, contract: DEFAULT_CONTRACT_WINDOW })}</option>
              {WINDOW_CHOICES.map((days) => (
                <option key={days} value={days}>
                  {t('review.window.days', { count: days })}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {state.status === 'ready' && state.data.items.length > 0 ? (
          <Field label={t('review.filter.label')} className="w-full sm:w-64">
            {(control) => {
              const counts = filterCounts(state.data.items);
              return (
                <Select {...control} name="filter" value={filter} onChange={(event) => setFilter(event.target.value as ReviewFilter)}>
                  {REVIEW_FILTERS.map((one) => (
                    <option key={one} value={one}>
                      {t(`review.filter.${one}`, { count: counts[one] })}
                    </option>
                  ))}
                </Select>
              );
            }}
          </Field>
        ) : null}
      </div>
      {notice ? (
        <InlineMessage tone="success" role="status" className="mb-4">
          {notice}
        </InlineMessage>
      ) : null}
      {done ? (
        <DecidedNotice
          row={done.row}
          decision={done.decision}
          mayChangePapers={mayWrite && done.row.employee_id !== myEmployee}
          onClosed={() => setDone(null)}
        />
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={CalendarCheckIcon} title={t('review.emptyTitle')} description={t('review.empty')} />
      ) : (
        <ReviewList
          rows={filterRows(state.data.items, filter)}
          mayWrite={mayWrite}
          mayOpenExitCase={mayOpenExitCase}
          myEmployee={myEmployee}
          onDecide={(row) => {
            setNotice(null);
            setDeciding(row);
          }}
          onOpinion={(row) => {
            setNotice(null);
            setAsking(row);
          }}
        />
      )}
      {deciding && state.status === 'ready' ? (
        <DecideDialog
          row={deciding}
          today={state.data.as_of}
          mayOpenExitCase={mayOpenExitCase}
          onClose={() => setDeciding(null)}
          onStale={() => {
            setDeciding(null);
            reload();
          }}
          onDecided={(decision) => {
            setDone({ row: deciding, decision });
            setDeciding(null);
            reload();
          }}
        />
      ) : null}
      {asking ? (
        <OpinionDialog
          row={asking}
          onClose={() => setAsking(null)}
          onStale={() => {
            setAsking(null);
            reload();
          }}
          onSaved={(saved) => {
            setAsking(null);
            setNotice(t('review.opinion.saved'));
            if (state.status === 'ready') {
              setData({ ...state.data, items: state.data.items.map((row) => (rowKey(row) === rowKey(saved) ? saved : row)) });
            }
          }}
        />
      ) : null}
    </>
  );
}

function ReviewList({
  rows,
  mayWrite,
  mayOpenExitCase,
  myEmployee,
  onDecide,
  onOpinion,
}: {
  rows: ReviewRow[];
  mayWrite: boolean;
  mayOpenExitCase: boolean;
  myEmployee: string | null;
  onDecide: (row: ReviewRow) => void;
  onOpinion: (row: ReviewRow) => void;
}) {
  const { t } = usePeopleTranslation();
  if (rows.length === 0) return <p className="text-sm text-muted-foreground">{t('review.filter.none')}</p>;
  return (
    <ul className="flex flex-col gap-3" aria-label={t('review.listLabel')}>
      {rows.map((row) => (
        <ReviewCard
          key={rowKey(row)}
          row={row}
          mayWrite={mayWrite}
          mayOpenExitCase={mayOpenExitCase}
          own={row.employee_id === myEmployee}
          onDecide={() => onDecide(row)}
          onOpinion={() => onOpinion(row)}
        />
      ))}
    </ul>
  );
}

function ReviewCard({
  row,
  mayWrite,
  mayOpenExitCase,
  own,
  onDecide,
  onOpinion,
}: {
  row: ReviewRow;
  mayWrite: boolean;
  mayOpenExitCase: boolean;
  own: boolean;
  onDecide: () => void;
  onOpinion: () => void;
}) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const subject = useSubjectLabel();
  const name = pick(row.full_name_ar, row.full_name_en);
  const decisions = decisionsFor(row, { mayOpenExitCase });
  return (
    <li className="flex flex-col gap-3 rounded-card border border-border p-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-base font-semibold">
            <Link
              href={PEOPLE_PATHS.employeeContract(row.employee_id)}
              className="rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
            >
              {name}
            </Link>{' '}
            <span className="text-xs font-normal text-muted-foreground">
              <Ltr>{row.employee_code}</Ltr>
            </span>
          </h2>
          <p className="text-sm">
            {subject(row)}
            {' · '}
            {t(`contractType.${row.contract_type}`)}
            {' · '}
            {t(row.saudi ? 'review.saudi' : 'review.nonSaudi')}
          </p>
        </div>
        <DueBadge daysLeft={row.days_left} />
      </div>
      <dl className="grid grid-cols-1 gap-x-8 gap-y-2 text-sm sm:grid-cols-2">
        <div className="flex flex-col gap-0.5">
          <dt className="text-xs font-medium text-muted-foreground">
            {t(row.subject === 'PROBATION_END' ? 'review.dueProbation' : 'review.dueContract')}
          </dt>
          <dd>
            {dates.civil(row.due_date)}
            <MovedDays row={row} />
          </dd>
        </div>
        <div className="flex flex-col gap-0.5">
          <dt className="text-xs font-medium text-muted-foreground">{t('review.opinion.label')}</dt>
          <dd>
            {row.opinion ? (
              <>
                {t(`review.decision.${row.opinion.opinion}`)}
                <span className="block text-xs text-muted-foreground">
                  {t('review.opinion.recordedAt', { at: dates.instant(row.opinion.recorded_at) })}
                </span>
                {row.opinion.note ? <span className="block whitespace-pre-line text-xs">{row.opinion.note}</span> : null}
              </>
            ) : (
              <span className="text-muted-foreground">{t('review.opinion.none')}</span>
            )}
          </dd>
        </div>
      </dl>
      {row.may_become_open_ended ? (
        <InlineMessage tone="warning">
          <span className="flex items-start gap-2">
            <ScaleIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
            {t('review.mayBecomeOpenEnded')}
          </span>
        </InlineMessage>
      ) : null}
      {row.late && row.legal_effect ? (
        <InlineMessage tone="danger">
          <span className="flex items-start gap-2">
            <CircleAlertIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
            <span>
              {t(`review.effect.${row.legal_effect}`, { date: dates.civil(row.due_date) })} {t('review.effect.nothingRecorded')}
            </span>
          </span>
        </InlineMessage>
      ) : null}
      {mayWrite ? (
        own ? (
          <p className="text-xs text-muted-foreground">{t('review.ownRow')}</p>
        ) : (
          <div className="flex flex-wrap items-center gap-2">
            {decisions.length > 0 ? (
              <Button onClick={onDecide} aria-label={t('review.decideFor', { name })}>
                {t('review.decide')}
              </Button>
            ) : null}
            <Button variant="outline" onClick={onOpinion} aria-label={t(row.opinion ? 'review.opinion.changeFor' : 'review.opinion.recordFor', { name })}>
              <MessageSquareIcon aria-hidden="true" />
              {t(row.opinion ? 'review.opinion.change' : 'review.opinion.record')}
            </Button>
            {endingHidden(row, mayOpenExitCase) ? (
              <p className="basis-full text-xs text-muted-foreground">{t('review.endingNeedsExitRight')}</p>
            ) : null}
          </div>
        )
      ) : null}
    </li>
  );
}

/** The days that moved the end of probation, and why (R-PR-09): a summary line and the days on demand. */
function MovedDays({ row }: { row: ReviewRow }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  if (row.moved_days.length === 0) return null;
  return (
    <details className="mt-1 text-xs text-muted-foreground">
      <summary className="cursor-pointer rounded-input outline-none focus-visible:ring-2 focus-visible:ring-ring">
        {t('review.moved.summary', { count: row.moved_days.length, date: dates.civil(row.plain_due_date) })}
      </summary>
      <ul className="mt-1 flex flex-col gap-0.5 ps-4">
        {row.moved_days.map((day) => (
          <li key={day.date}>
            {dates.civil(day.date)} · {t(`review.pause.${day.reason}`)}
          </li>
        ))}
      </ul>
    </details>
  );
}

/** After a decision: what it did, the way on, and the paper of the decision on its history line (T-0208). */
function DecidedNotice({
  row,
  decision,
  mayChangePapers,
  onClosed,
}: {
  row: ReviewRow;
  decision: ContractDecision;
  mayChangePapers: boolean;
  onClosed: () => void;
}) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const name = pick(row.full_name_ar, row.full_name_en);
  const next = decision.next_contract;
  const sentence =
    decision.decision === 'CONFIRM'
      ? t('review.done.CONFIRM', { name, date: dates.civil(decision.due_date) })
      : decision.decision === 'EXTEND'
        ? t('review.done.EXTEND', { name, date: decision.new_probation_end_date ? dates.civil(decision.new_probation_end_date) : '' })
        : decision.decision === 'RENEW'
          ? next?.end_date
            ? t('review.done.RENEW', { name, start: dates.civil(next.start_date), end: dates.civil(next.end_date) })
            : t('review.done.RENEW_OPEN', { name, start: next ? dates.civil(next.start_date) : '' })
          : t(`review.done.${decision.decision}`, { name, date: decision.last_working_day ? dates.civil(decision.last_working_day) : '' });
  return (
    <InlineMessage tone="success" role="status" className="mb-4 flex flex-col gap-2">
      <p>{sentence}</p>
      {decision.exit_case_id ? <p>{t('review.done.exitCase')}</p> : null}
      {decision.decision === 'RENEW' ? <p>{t('review.done.platform')}</p> : null}
      <p>
        <Link
          href={PEOPLE_PATHS.employeeContract(row.employee_id)}
          className="rounded-input font-medium underline outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          {t('review.done.openFile', { name })}
        </Link>
      </p>
      {mayChangePapers ? (
        <>
          <p>{t('review.done.paper')}</p>
          <DecisionPapers
            papers={papersOfSavedContract(decision.history_event_id)}
            mayChange
            of={t(`review.decision.${decision.decision}`)}
            onClosed={onClosed}
          />
        </>
      ) : null}
    </InlineMessage>
  );
}
