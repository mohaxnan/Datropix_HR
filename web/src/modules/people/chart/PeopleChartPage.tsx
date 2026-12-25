import { ArrowLeftIcon, ArrowRightIcon, NetworkIcon, SearchXIcon, UsersIcon } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type LoadState, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { PEOPLE_PATHS } from '../paths';
import { useBilingual } from '../peopleUi';
import { AssignDialog } from '../structure/AssignDialog';
import { AssignOutcome, type Outcome } from '../structure/AssignOutcome';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type ChartNode, type ChartPerson, chartApi } from './chartApi';
import { ChartLevelList, PathAbove, PersonBranch } from './ChartParts';
import { ChartSearch } from './ChartSearch';
import { CHART_PAGE_SIZE, type ChartControls, type Level, TOP, appendPage, failedLevel, levelsToRefresh, loadingLevel, readChartPerson, readyLevel } from './chartModel';

const lightLink =
  'inline-flex min-h-(--control-height-sm) items-center gap-1 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

/**
 * `/people/chart` — people along the reporting line (T-0263 S2), from the reader's top level, or from one
 * person (`?person=`) with the names of his managers above him. Each node opens its direct reports on
 * demand, one level and one page at a time, so a large company stays fast.
 */
export function PeopleChartPage() {
  const { t, i18n } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick } = useBilingual();
  const person = readChartPerson(useLocationSearch());
  const Back = i18n.dir() === 'rtl' ? ArrowRightIcon : ArrowLeftIcon;

  const [levels, setLevels] = useState<ReadonlyMap<string, Level>>(new Map());
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [assigning, setAssigning] = useState<ChartNode | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const asked = useRef(new Set<string>());
  const outcomeRef = useRef<HTMLDivElement>(null);
  const personHeading = useRef<HTMLHeadingElement>(null);

  // The person to start from (null = the top level); a 404 = not on this reader's chart.
  const [start, setStart] = useState<LoadState<ChartPerson> | null>(null);
  const [attempt, setAttempt] = useState(0);

  const setLevel = useCallback((id: string, change: (level: Level) => Level) => {
    setLevels((previous) => {
      const level = previous.get(id);
      if (!level) return previous;
      return new Map(previous).set(id, change(level));
    });
  }, []);

  const read = useCallback(
    (id: string, cursor?: string) =>
      id === TOP
        ? chartApi.top(client, { limit: CHART_PAGE_SIZE, cursor })
        : chartApi.reports(client, id, { limit: CHART_PAGE_SIZE, cursor }),
    [client],
  );

  /** One level, first page; asked once per node until the chart is read again. */
  const load = useCallback(
    (id: string) => {
      if (asked.current.has(id)) return;
      asked.current.add(id);
      setLevels((previous) => new Map(previous).set(id, loadingLevel()));
      void callApi(() => read(id)).then((answer) => {
        setLevels((previous) => new Map(previous).set(id, answer.ok ? readyLevel(answer.data) : failedLevel(answer.failure)));
      });
    },
    [read],
  );

  const retry = useCallback(
    (id: string) => {
      asked.current.delete(id);
      load(id);
    },
    [load],
  );

  const more = useCallback(
    (id: string) => {
      const level = levels.get(id);
      if (!level?.next || level.loadingMore) return;
      const cursor = level.next;
      setLevel(id, (current) => ({ ...current, loadingMore: true, moreFailure: null }));
      void callApi(() => read(id, cursor)).then((answer) => {
        setLevel(id, (current) =>
          answer.ok ? appendPage(current, answer.data) : { ...current, loadingMore: false, moreFailure: answer.failure },
        );
      });
    },
    [levels, read, setLevel],
  );

  const toggle = useCallback((id: string) => {
    setOpen((previous) => {
      const next = new Set(previous);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  // A new starting point: a fresh chart. The person starts open (his direct reports are what one came for).
  useEffect(() => {
    let active = true;
    asked.current = new Set();
    setLevels(new Map());
    setOpen(person ? new Set([person]) : new Set());
    setOutcome(null);
    if (!person) {
      setStart(null);
      load(TOP);
      return;
    }
    setStart({ status: 'loading' });
    void callApi(() => chartApi.person(client, person)).then((answer) => {
      if (active) setStart(answer.ok ? { status: 'ready', data: answer.data } : { status: 'failed', failure: answer.failure });
    });
    return () => {
      active = false;
    };
  }, [client, person, load, attempt]);

  // After a search jump the focus goes to the person, so a screen reader hears where he landed.
  useEffect(() => {
    if (start?.status === 'ready') personHeading.current?.focus();
  }, [start?.status]);

  useEffect(() => {
    if (outcome) outcomeRef.current?.focus();
  }, [outcome]);

  /** After an assignment: the open levels again, without a loading flash (the outcome keeps the focus). */
  async function refresh() {
    const keys = levelsToRefresh(levels, open);
    const [again, answers] = await Promise.all([
      person ? callApi(() => chartApi.person(client, person)) : null,
      Promise.all(keys.map(async (key) => [key, await callApi(() => read(key))] as const)),
    ]);
    if (again) setStart(again.ok ? { status: 'ready', data: again.data } : { status: 'failed', failure: again.failure });
    asked.current = new Set(answers.filter(([, answer]) => answer.ok).map(([key]) => key));
    setLevels(new Map(answers.flatMap(([key, answer]) => (answer.ok ? [[key, readyLevel(answer.data)] as const] : []))));
  }

  const limited = start ? start.status === 'ready' && start.data.limited : (levels.get(TOP)?.limited ?? false);
  // Assigning needs the company-wide write right (as on the gap lists); a reader of only some employees cannot.
  const mayAssign = can(PERMISSION.employeeWrite) && !limited;
  const controls: ChartControls = { levels, open, toggle, load, more, assign: mayAssign ? setAssigning : null };
  const top = levels.get(TOP);

  return (
    <>
      <PageHeader
        title={t('chart.title')}
        subtitle={t('chart.subtitle')}
        actions={
          <Link href={PEOPLE_PATHS.structure} className={lightLink}>
            {t('chart.toStructure')}
          </Link>
        }
      />
      <ChartSearch />
      {outcome ? <AssignOutcome ref={outcomeRef} outcome={outcome} onDismiss={() => setOutcome(null)} /> : null}
      {limited ? (
        <InlineMessage tone="info" role="status" className="mb-4">
          {t('chart.limited')}
        </InlineMessage>
      ) : null}
      {start ? (
        <section aria-labelledby="chart-person-heading" className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 id="chart-person-heading" ref={personHeading} tabIndex={-1} className="rounded-input text-base font-semibold outline-none focus-visible:ring-2 focus-visible:ring-ring">
              {start.status === 'ready'
                ? t('chart.fromPerson', { name: pick(start.data.node.employee.full_name_ar, start.data.node.employee.full_name_en) })
                : t('chart.fromPersonUnknown')}
            </h2>
            <Link href={PEOPLE_PATHS.chart} className={lightLink}>
              <Back className="size-4" aria-hidden="true" />
              {t('chart.backToTop')}
            </Link>
          </div>
          {start.status === 'loading' ? (
            <LoadingState lines={3} label={t('chart.loadingPerson')} />
          ) : start.status === 'failed' ? (
            start.failure.code === 'NOT_FOUND' ? (
              <EmptyState icon={SearchXIcon} headingLevel={3} title={t('chart.notOnChartTitle')} description={t('chart.notOnChart')} />
            ) : (
              <ApiFailureState failure={start.failure} onRetry={() => setAttempt((n) => n + 1)} headingLevel={3} />
            )
          ) : (
            <>
              <PathAbove person={start.data} />
              <ul className="flex flex-col gap-2" aria-label={t('chart.treeLabel')}>
                <PersonBranch node={start.data.node} controls={controls} retry={retry} isRoot />
              </ul>
            </>
          )}
        </section>
      ) : !top || top.status === 'loading' ? (
        <LoadingState lines={4} label={t('chart.loading')} />
      ) : top.status === 'failed' && top.failure ? (
        <ApiFailureState failure={top.failure} onRetry={() => retry(TOP)} />
      ) : top.items.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('chart.emptyTitle')} description={t(top.limited ? 'chart.emptyLimited' : 'chart.empty')} />
      ) : (
        <section aria-labelledby="chart-top-heading">
          <h2 id="chart-top-heading" className="mb-1 flex items-center gap-2 text-base font-semibold">
            <NetworkIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            {t('chart.topHeading')}
          </h2>
          <p className="mb-3 text-sm text-muted-foreground">{t('chart.topHelp')}</p>
          <ChartLevelList id={TOP} level={top} ownerName={null} controls={controls} retry={retry} />
        </section>
      )}
      {assigning ? (
        <AssignDialog
          field="MANAGER"
          employees={[{ id: assigning.employee.id, name: pick(assigning.employee.full_name_ar, assigning.employee.full_name_en) }]}
          onClose={() => setAssigning(null)}
          onDone={(result, input) => {
            const names = new Map([[assigning.employee.id, pick(assigning.employee.full_name_ar, assigning.employee.full_name_en)]]);
            setAssigning(null);
            setOutcome({ result, input, names });
            void refresh();
          }}
        />
      ) : null}
    </>
  );
}
