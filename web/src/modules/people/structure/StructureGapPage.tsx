import { ArrowLeftIcon, ArrowRightIcon, Building2Icon, CircleCheckIcon, ClockIcon, InfoIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { PEOPLE_PATHS } from '../paths';
import { Badge, Ltr, NotSet, tdClasses, thClasses, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { AssignDialog } from './AssignDialog';
import { AssignOutcome, type Outcome } from './AssignOutcome';
import { type StructureGap, type StructureGapRow, structureApi } from './structureApi';
import { GAP_FIELD, GAP_PAGE_SIZE, MAX_CHOSEN, keepChosen, readGap, waitingIds } from './structureModel';

/** `/people/structure/gaps?gap=` — one gap's employees, chosen one by one or together, and given what they lack. */
export function StructureGapPage() {
  const { t } = usePeopleTranslation();
  const gap = readGap(useLocationSearch());
  if (!gap) {
    return (
      <>
        <PageHeader title={t('structure.title')} />
        <EmptyState
          title={t('structure.unknownGap')}
          action={
            <Link href={PEOPLE_PATHS.structure} className="text-primary underline-offset-2 hover:underline">
              {t('structure.back')}
            </Link>
          }
        />
      </>
    );
  }
  return <GapList key={gap} gap={gap} />;
}

function GapList({ gap }: { gap: StructureGap }) {
  const { t, i18n } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick } = useBilingual();
  const dates = useDateFormatters();
  const field = GAP_FIELD[gap];
  const first = () => structureApi.gap(client, { gap, limit: GAP_PAGE_SIZE });
  const { state, reload, setData } = useApiLoad(first, [client, gap]);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [assigning, setAssigning] = useState<StructureGapRow[] | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  // Employees whose change waits for a later day: they stay on the list until then (q667-3).
  const [waiting, setWaiting] = useState<Map<string, string>>(new Map());
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  const outcomeRef = useRef<HTMLDivElement>(null);
  const Back = i18n.dir() === 'rtl' ? ArrowRightIcon : ArrowLeftIcon;

  const rows = state.status === 'ready' ? state.data.items : [];
  // Assigning needs the company-wide write right; a reader of only some employees cannot.
  const mayAssign = can(PERMISSION.employeeWrite) && state.status === 'ready' && !state.data.limited;
  const full = chosen.size >= MAX_CHOSEN;

  useEffect(() => {
    if (outcome) outcomeRef.current?.focus();
  }, [outcome]);

  function toggle(id: string, on: boolean) {
    setChosen((previous) => {
      const next = new Set(previous);
      if (on && next.size < MAX_CHOSEN) next.add(id);
      else next.delete(id);
      return next;
    });
  }

  function toggleAll(on: boolean) {
    setChosen((previous) => {
      if (!on) return new Set([...previous].filter((id) => !rows.some((row) => row.employee.id === id)));
      const next = new Set(previous);
      for (const row of rows) if (next.size < MAX_CHOSEN) next.add(row.employee.id);
      return next;
    });
  }

  async function loadMore() {
    if (state.status !== 'ready' || !state.data.page.next_cursor) return;
    setLoadingMore(true);
    setMoreFailure(null);
    const more = await callApi(() => structureApi.gap(client, { gap, limit: GAP_PAGE_SIZE, cursor: state.data.page.next_cursor ?? undefined }));
    setLoadingMore(false);
    if (!more.ok) {
      setMoreFailure(more.failure);
      return;
    }
    const seen = new Set(state.data.items.map((row) => row.employee.id));
    setData({ ...more.data, items: [...state.data.items, ...more.data.items.filter((row) => !seen.has(row.employee.id))] });
  }

  /** After an assignment: the first page again, without a loading flash (the outcome keeps the focus). */
  async function refresh() {
    const again = await callApi(first);
    if (!again.ok) {
      reload();
      return;
    }
    setData(again.data);
    // Only people still on the screen stay chosen: a refused one from a later page is not shown again (u677-1).
    const shown = new Set(again.data.items.map((row) => row.employee.id));
    setChosen((previous) => new Set([...previous].filter((id) => shown.has(id))));
  }

  const name = (row: StructureGapRow) => pick(row.employee.full_name_ar, row.employee.full_name_en);
  const allOnPage = rows.length > 0 && rows.every((row) => chosen.has(row.employee.id));
  const someOnPage = rows.some((row) => chosen.has(row.employee.id));

  return (
    <>
      <PageHeader
        title={t(`structure.gap.${gap}.title`)}
        subtitle={t(`structure.gap.${gap}.help`)}
        actions={
          <Link
            href={PEOPLE_PATHS.structure}
            className="inline-flex min-h-(--control-height-sm) items-center gap-1 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
          >
            <Back className="size-4" aria-hidden="true" />
            {t('structure.back')}
          </Link>
        }
      />
      {gap === 'WITHOUT_MANAGER' ? (
        <p className="mb-4 flex items-start gap-2 text-sm text-muted-foreground">
          <InfoIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
          {t('structure.gap.WITHOUT_MANAGER.top')}
        </p>
      ) : null}
      {outcome ? (
        <AssignOutcome ref={outcomeRef} outcome={outcome} onDismiss={() => setOutcome(null)} />
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : rows.length === 0 ? (
        <EmptyState icon={CircleCheckIcon} title={t(`structure.gap.${gap}.emptyTitle`)} description={t(state.data.limited ? 'structure.emptyGapLimited' : 'structure.emptyGap')} />
      ) : (
        <>
          {state.data.limited ? (
            <InlineMessage tone="info" role="status" className="mb-4">
              {t('structure.limitedList')}
            </InlineMessage>
          ) : null}
          {mayAssign ? (
            <div className="mb-3 flex flex-wrap items-center gap-3" role="group" aria-label={t('structure.chosenGroup')}>
              <span className="text-sm" aria-live="polite">
                {t('structure.chosenCount', { n: chosen.size })}
              </span>
              <Button
                type="button"
                disabled={chosen.size === 0}
                onClick={() => setAssigning(rows.filter((row) => chosen.has(row.employee.id)))}
              >
                {t('structure.assignChosen', { field: t(`job.field.${field}`) })}
              </Button>
              {chosen.size > 0 ? (
                <Button type="button" variant="outline" onClick={() => setChosen(new Set())}>
                  {t('structure.clearChosen')}
                </Button>
              ) : null}
              {full ? <span className="text-sm text-muted-foreground">{t('structure.chosenFull', { max: MAX_CHOSEN })}</span> : null}
            </div>
          ) : null}
          <div className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)} role="region" aria-label={t('structure.caption')} tabIndex={0}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t(`structure.gap.${gap}.title`)}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  {mayAssign ? (
                    <th scope="col" className={cn(thClasses, 'w-10')}>
                      <input
                        type="checkbox"
                        className="size-4 accent-primary"
                        aria-label={t('structure.chooseAll')}
                        checked={allOnPage}
                        ref={(box) => {
                          if (box) box.indeterminate = someOnPage && !allOnPage;
                        }}
                        onChange={(event) => toggleAll(event.target.checked)}
                      />
                    </th>
                  ) : null}
                  <th scope="col" className={thClasses}>{t('structure.col.employee')}</th>
                  <th scope="col" className={thClasses}>{t('job.field.ORG_UNIT')}</th>
                  <th scope="col" className={thClasses}>{t('job.field.POSITION')}</th>
                  <th scope="col" className={thClasses}>{t('job.field.MANAGER')}</th>
                  <th scope="col" className={thClasses}>{t('job.field.WORK_LOCATION')}</th>
                  {mayAssign ? (
                    <th scope="col" className={thClasses}>
                      <span className="sr-only">{t('structure.col.action')}</span>
                    </th>
                  ) : null}
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => {
                  const id = row.employee.id;
                  const due = waiting.get(id);
                  return (
                    <tr key={id} className={cn('border-t border-border', chosen.has(id) && 'bg-muted')}>
                      {mayAssign ? (
                        <td className={tdClasses}>
                          <input
                            type="checkbox"
                            className="size-4 accent-primary"
                            aria-label={t('structure.choose', { name: name(row) })}
                            checked={chosen.has(id)}
                            disabled={full && !chosen.has(id)}
                            onChange={(event) => toggle(id, event.target.checked)}
                          />
                        </td>
                      ) : null}
                      <th scope="row" className={thClasses}>
                        <Link
                          href={PEOPLE_PATHS.employeeJob(id)}
                          className="rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                        >
                          {name(row)}
                        </Link>
                        <span className="block text-xs font-normal text-muted-foreground">
                          <Ltr>{row.employee.employee_code}</Ltr>
                        </span>
                        {row.top_of_company ? (
                          <span className="mt-1 block">
                            <Badge tone="info" icon={Building2Icon}>
                              {t('structure.topOfCompany')}
                            </Badge>
                          </span>
                        ) : null}
                        {due ? (
                          <span className="mt-1 block">
                            <Badge tone="info" icon={ClockIcon}>
                              {t('structure.waits', { date: dates.civil(due) })}
                            </Badge>
                          </span>
                        ) : null}
                      </th>
                      <td className={tdClasses}>{row.org_unit ? pick(row.org_unit.name_ar, row.org_unit.name_en) : <NotSet />}</td>
                      <td className={tdClasses}>{row.position ? pick(row.position.name_ar, row.position.name_en) : <NotSet />}</td>
                      <td className={tdClasses}>
                        {row.manager ? (
                          gap === 'WITHOUT_MANAGER' ? (
                            t('structure.managerLeft', { name: pick(row.manager.full_name_ar, row.manager.full_name_en) })
                          ) : (
                            pick(row.manager.full_name_ar, row.manager.full_name_en)
                          )
                        ) : (
                          <NotSet />
                        )}
                      </td>
                      <td className={tdClasses}>{row.work_location ? pick(row.work_location.name_ar, row.work_location.name_en) : <NotSet />}</td>
                      {mayAssign ? (
                        <td className={tdClasses}>
                          <Button type="button" size="sm" variant="outline" onClick={() => setAssigning([row])}>
                            <span aria-hidden="true">{t('structure.assignOne')}</span>
                            <span className="sr-only">{t('structure.assignOneOf', { field: t(`job.field.${field}`), name: name(row) })}</span>
                          </Button>
                        </td>
                      ) : null}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
          {state.data.page.has_more ? (
            <div className="mt-4">
              <Button variant="outline" onClick={() => void loadMore()} disabled={loadingMore}>
                {loadingMore ? t('common.loadingMore') : t('common.loadMore')}
              </Button>
            </div>
          ) : null}
        </>
      )}
      {assigning ? (
        <AssignDialog
          field={field}
          employees={assigning.map((row) => ({ id: row.employee.id, name: name(row) }))}
          onClose={() => setAssigning(null)}
          onDone={(result, input) => {
            const names = new Map(assigning.map((row) => [row.employee.id, name(row)]));
            setAssigning(null);
            setChosen((previous) => keepChosen(previous, result.items));
            setWaiting((previous) => {
              const next = new Map(previous);
              for (const id of waitingIds(result.items)) next.set(id, input.effective_date);
              return next;
            });
            setOutcome({ result, input, names });
            void refresh();
          }}
        />
      ) : null}
    </>
  );
}
