import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Link, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { LoadMore, Ltr } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { useAssetSteps } from './assetSteps';
import { useAssignmentSteps } from './assignmentSteps';
import { custodyApi } from './custodyApi';
import { stateOf } from './custodyModel';
import { AssetStateBadge, AssignmentsTable, Money, useTypeName } from './custodyUi';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

/** Without the right to it the history is not asked for. */
const noHistory = (): ReturnType<typeof custodyApi.listAssignments> =>
  Promise.resolve({ data: { items: [], page: { has_more: false, next_cursor: null } }, response: new Response(null, { status: 200 }) });

/** `/custody/assets/<id>` */
export function AssetRoutePage() {
  const id = usePathname().replace(/\/+$/, '').split('/').pop() ?? '';
  return <AssetPage key={id} id={id} />;
}

/** One item of the catalogue: what it is, where it is now, and everybody who had it. */
export function AssetPage({ id }: { id: string }) {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const typeName = useTypeName();
  const directory = useEmployeeDirectory();
  const mayReadHistory = can(PERMISSION.custodyAssignmentRead);
  const load = useApiLoad(() => custodyApi.getAsset(client, id), [client, id]);
  const history = usePaged((cursor) => (mayReadHistory ? custodyApi.listAssignments(client, { asset_id: id, cursor }) : noHistory()), [client, id, mayReadHistory]);
  const reload = () => {
    load.reload();
    history.reload();
  };
  const asset = useAssetSteps(reload);
  const movements = useAssignmentSteps(reload);
  const back = (
    <p className="mb-4 text-sm">
      <Link href={CUSTODY_PATHS.assets} className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0">
        {t('item.back')}
      </Link>
    </p>
  );
  if (load.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') {
    return (
      <>
        {back}
        <ApiFailureState failure={load.state.failure} onRetry={load.reload} />
      </>
    );
  }
  const item = load.state.data;
  const state = stateOf(item);
  const number = item.custody_type?.number_kind;
  const lines = [
    { label: t('field.code'), value: <Ltr>{item.asset_code}</Ltr> },
    { label: t('type.label'), value: typeName(item.custody_type, item.category) },
    // "None" for a type whose items have no number, unless one was written down anyway.
    ...(number === 'NONE' && !item.serial_number
      ? []
      : [{ label: t(number && number !== 'NONE' ? `number.${number}` : 'field.serial'), value: item.serial_number ? <Ltr>{item.serial_number}</Ltr> : '—' }]),
    { label: t('col.value'), value: item.value === null ? '—' : <Money halalas={item.value} unit /> },
    ...(state === 'ASSIGNED' && item.current_employee_id
      ? [{ label: t('col.holder'), value: directory.name(item.current_employee_id) || t('common.unknownEmployee') }]
      : []),
    ...(item.retired_at ? [{ label: t('item.retiredAt'), value: dates.instant(item.retired_at) }] : []),
    ...(item.note ? [{ label: t('field.note'), value: item.note }] : []),
  ];
  return (
    <>
      {back}
      <PageHeader title={item.name} actions={<AssetStateBadge state={state} />} />
      {asset.notice}
      {movements.notice}
      <section aria-label={t('item.details')} className="mb-8 rounded-card border border-border bg-card p-4">
        <dl className="grid gap-x-8 gap-y-3 text-sm sm:grid-cols-2 lg:grid-cols-3">
          {lines.map(({ label, value }) => (
            <div key={label}>
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="whitespace-pre-line wrap-anywhere">{value}</dd>
            </div>
          ))}
        </dl>
        {state === 'MAINTENANCE' || state === 'LOST' ? (
          <InlineMessage tone="warning" className="mt-4">
            {t(`item.now.${state}`)}
          </InlineMessage>
        ) : null}
        {/* Taking back and passing on stand beside the holder in the history. */}
        <div className="mt-4 flex flex-wrap gap-2 empty:hidden">{asset.actions(item, { movements: !mayReadHistory })}</div>
      </section>
      <section aria-labelledby="custody-history" className="flex flex-col gap-3">
        <h2 id="custody-history" className="text-lg font-semibold">
          {t('item.history')}
        </h2>
        {!mayReadHistory ? (
          <p className="text-sm text-muted-foreground">{t('item.historyDenied')}</p>
        ) : history.state.status === 'loading' ? (
          <LoadingState lines={3} />
        ) : history.state.status === 'failed' ? (
          history.state.failure.kind === 'denied' ? (
            <p className="text-sm text-muted-foreground">{t('item.historyDenied')}</p>
          ) : (
            <ApiFailureState failure={history.state.failure} onRetry={history.reload} headingLevel={3} />
          )
        ) : history.items.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('item.historyEmpty')}</p>
        ) : (
          <>
            <AssignmentsTable
              assignments={history.items}
              caption={t('item.history')}
              holder={(assignment) => directory.name(assignment.employee_id) || t('common.unknownEmployee')}
              hideAsset
              actions={movements.actions}
            />
            <LoadMore hasMore={history.hasMore} loading={history.loadingMore} failure={history.moreFailure} onClick={() => void history.loadMore()} />
          </>
        )}
      </section>
      {asset.dialogs}
      {movements.dialogs}
    </>
  );
}
