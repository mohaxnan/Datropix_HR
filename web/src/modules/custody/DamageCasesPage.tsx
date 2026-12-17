import { PackageSearchIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FilterTabs, LoadMore, Ltr, TableRegion } from '@/modules/approvals/approvalsUi';
import { useNarrow } from '@/modules/approvals/designer/designerUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { useAssignmentSteps } from './assignmentSteps';
import { custodyApi } from './custodyApi';
import type { CustodySummary, DamageCase, DamageStatus } from './custodyTypes';
import { AssignmentsTable, CustodyTabs, Money, moneyClasses, tdClasses, thClasses } from './custodyUi';
import { notTold } from './damageModel';
import { CaseLink, DamageBadge } from './damageUi';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

type View = 'undecided' | 'notTold' | 'objections' | 'due' | 'withoutCase' | 'all';
const VIEWS: ReadonlyArray<{ key: View; status?: DamageStatus; objections?: true; untold?: true; count?: keyof CustodySummary }> = [
  { key: 'undecided', status: 'OPEN', count: 'damage_undecided' },
  { key: 'notTold', untold: true, count: 'charges_not_told' },
  { key: 'objections', objections: true, count: 'objections_open' },
  { key: 'due', status: 'CHARGED' },
  { key: 'withoutCase', count: 'returns_without_case' },
  { key: 'all' },
];

/** `/custody/damage-cases`: what waits for a decision, for telling the employee or for an answer, what is still owed,
 * and everything before; and the items that came back damaged, lost or incomplete and have no case yet. */
export function DamageCasesPage() {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const [view, setView] = useState<View>('undecided');
  const summary = useApiLoad(() => custodyApi.summary(client), [client]);
  const counts = summary.state.status === 'ready' ? summary.state.data : null;
  return (
    <>
      <PageHeader title={t('damage.list.title')} subtitle={t('damage.list.subtitle')} />
      <CustodyTabs current={CUSTODY_PATHS.damageCases} />
      <FilterTabs
        label={t('damage.list.filter')}
        tabs={VIEWS.map(({ key, count }) => {
          const n = count ? counts?.[count] : undefined;
          return { key, label: n === undefined ? t(`damage.list.view.${key}`) : `${t(`damage.list.view.${key}`)} (${n})` };
        })}
        value={view}
        onChange={setView}
      />
      {view === 'withoutCase' ? <WithoutCase /> : <Cases key={view} view={view} />}
    </>
  );
}

function Cases({ view }: { view: View }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const directory = useEmployeeDirectory();
  const narrow = useNarrow();
  const { status, objections, untold } = VIEWS.find((candidate) => candidate.key === view)!;
  const list = usePaged((cursor) => custodyApi.listDamageCases(client, { status, objection_open: objections, not_told: untold, cursor }), [client, status, objections, untold]);
  const name = (item: DamageCase) => directory.name(item.employee_id) || t('common.unknownEmployee');
  const caption = t('damage.list.caption');
  return (
    <>
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={PackageSearchIcon} title={t(`damage.list.empty.${view}`)} description={t('damage.list.emptyHint')} />
      ) : (
        <>
          {narrow ? (
            <ul aria-label={caption} className="flex flex-col gap-3">
              {list.items.map((item) => (
                <DamageCard key={item.id} item={item} holder={name(item)} />
              ))}
            </ul>
          ) : (
            <TableRegion label={caption}>
              <table className="w-full text-sm">
                <caption className="sr-only">{caption}</caption>
                <thead className="bg-muted text-muted-foreground">
                  <tr>
                    <th scope="col" className={thClasses}>{t('field.employee')}</th>
                    <th scope="col" className={thClasses}>{t('col.asset')}</th>
                    <th scope="col" className={moneyClasses}>{t('damage.list.cost')}</th>
                    <th scope="col" className={moneyClasses}>{t('damage.list.due')}</th>
                    <th scope="col" className={moneyClasses}>{t('damage.money.remaining')}</th>
                    <th scope="col" className={thClasses}>{t('col.status')}</th>
                    <th scope="col" className={thClasses}>
                      <span className="sr-only">{t('col.actions')}</span>
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {list.items.map((item) => (
                    <tr key={item.id} className="border-t border-border">
                      <th scope="row" className={thClasses}>
                        <Link href={`${PEOPLE_PATHS.employee(item.employee_id)}?tab=custody`} className="text-primary underline-offset-4 hover:underline">
                          {name(item)}
                        </Link>
                      </th>
                      <td className={tdClasses}>
                        {item.asset_name}
                        <span className="block text-xs text-muted-foreground">
                          {t(`damage.cause.${item.cause}`)} · <Ltr>{item.asset_code}</Ltr>
                        </span>
                      </td>
                      <td className={moneyClasses}><Money halalas={item.estimated_cost} /></td>
                      <td className={moneyClasses}>{item.due_amount === null ? '—' : <Money halalas={item.due_amount} />}</td>
                      <td className={moneyClasses}>{item.due_amount === null ? '—' : <Money halalas={item.remaining} />}</td>
                      <td className={tdClasses}><DamageBadge item={item} /></td>
                      <td className={tdClasses}><CaseLink id={item.id} of={item.asset_name} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          )}
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}

/** Items that came back damaged, lost or incomplete, and nobody looked into it: a case is opened from here. */
function WithoutCase() {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const directory = useEmployeeDirectory();
  const list = usePaged((cursor) => custodyApi.listAssignments(client, { without_case: true, cursor }), [client]);
  const steps = useAssignmentSteps(list.reload);
  if (list.state.status === 'loading') return <LoadingState lines={5} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  if (list.items.length === 0) return <EmptyState icon={PackageSearchIcon} title={t('damage.list.empty.withoutCase')} description={t('damage.list.withoutCaseHint')} />;
  return (
    <>
      <p className="mb-4 text-sm text-muted-foreground">{t('damage.list.withoutCaseHint')}</p>
      {steps.notice}
      <AssignmentsTable
        assignments={list.items}
        caption={t('damage.list.view.withoutCase')}
        holder={(assignment) => directory.name(assignment.employee_id) || t('common.unknownEmployee')}
        actions={steps.actions}
      />
      <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
      {steps.dialogs}
    </>
  );
}

/** One case as a card: on a phone, and on the employee's own page. */
export function DamageCard({ item, holder, own = false }: { item: DamageCase; holder?: string; own?: boolean }) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  return (
    <li className={`flex min-w-0 flex-col gap-2 rounded-card border bg-card p-4 text-sm ${own && item.may_object ? 'border-warning-border' : 'border-border'}`}>
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h3 className="font-semibold wrap-anywhere">{t(`damage.title.${item.cause}`, { name: item.asset_name })}</h3>
          {holder ? <p>{holder}</p> : null}
        </div>
        <DamageBadge item={item} own={own} />
      </div>
      {item.status === 'CHARGED' ? (
        <p>
          {t('damage.money.due')}: <Money halalas={item.due_amount ?? 0} unit /> · {t('damage.money.remaining')}: <Money halalas={item.remaining} unit />
        </p>
      ) : null}
      {item.may_object && item.objection_deadline ? <p>{t(own ? 'damage.untilOwn' : 'damage.until', { date: dates.civil(item.objection_deadline) })}</p> : null}
      {own && notTold(item) ? <p>{t('damage.startsOwn')}</p> : null}
      <CaseLink id={item.id} of={item.asset_name} />
    </li>
  );
}
