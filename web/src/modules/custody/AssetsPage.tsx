import { ArchiveIcon, PackageIcon, PencilIcon, PlusIcon, UndoIcon, UserPlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, Ltr, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { AssetDialog, AssignDialog, RetireDialog, ReturnDialog } from './CustodyDialogs';
import { custodyApi } from './custodyApi';
import type { Asset, AssetStatus, Assignment } from './custodyTypes';
import { AssetStatusBadge, Money, RowButton, moneyClasses, tdClasses, thClasses } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

type Filter = 'ALL' | AssetStatus;
const FILTERS: Filter[] = ['ALL', 'AVAILABLE', 'ASSIGNED', 'RETIRED'];

type Dialog =
  | { kind: 'add' }
  | { kind: 'edit'; asset: Asset }
  | { kind: 'assign'; asset: Asset }
  | { kind: 'return'; assignment: Assignment }
  | { kind: 'retire'; asset: Asset };

/**
 * `/custody/assets` — the company's custody catalog (laptops, phones, vehicles, cards …) with the
 * current holder; HR adds / edits / retires assets, hands them to employees and records returns.
 */
export function AssetsPage() {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const [filter, setFilter] = useState<Filter>('ALL');
  const list = usePaged((cursor) => custodyApi.listAssets(client, { status: filter === 'ALL' ? undefined : filter, cursor }), [client, filter]);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [opening, setOpening] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const mayManageAssets = can(PERMISSION.custodyAssetManage);
  const mayAssign = can(PERMISSION.custodyAssignmentManage);

  const done = (text: string) => {
    setDialog(null);
    setNotice(text);
    list.reload();
  };

  async function openReturn(asset: Asset) {
    if (!asset.current_assignment_id) return;
    setOpening(asset.id);
    setFailure(null);
    const outcome = await callApi(() => custodyApi.getAssignment(client, asset.current_assignment_id!));
    setOpening(null);
    if (outcome.ok) setDialog({ kind: 'return', assignment: outcome.data });
    else setFailure(outcome.failure);
  }

  const caption = t('assets.caption');
  return (
    <>
      <PageHeader
        title={t('assets.title')}
        subtitle={t('assets.subtitle')}
        actions={
          mayManageAssets ? (
            <Button type="button" onClick={() => setDialog({ kind: 'add' })}>
              <PlusIcon aria-hidden="true" />
              {t('assets.add')}
            </Button>
          ) : null
        }
      />
      <Notice text={notice} />
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <FilterTabs
        label={t('assets.filter')}
        tabs={FILTERS.map((key) => ({ key, label: key === 'ALL' ? t('assets.all') : t(`assetStatus.${key}`) }))}
        value={filter}
        onChange={setFilter}
      />
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState
          icon={PackageIcon}
          title={filter === 'ALL' ? t('assets.emptyTitle') : t('assets.emptyFiltered')}
          description={t('assets.empty')}
        />
      ) : (
        <>
          <TableRegion label={caption}>
            <table className="w-full text-sm">
              <caption className="sr-only">{caption}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={thClasses}>{t('col.asset')}</th>
                  <th scope="col" className={thClasses}>{t('col.status')}</th>
                  <th scope="col" className={thClasses}>{t('col.holder')}</th>
                  <th scope="col" className={moneyClasses}>{t('col.value')}</th>
                  <th scope="col" className={thClasses}>
                    <span className="sr-only">{t('col.actions')}</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {list.items.map((asset) => (
                  <tr key={asset.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      {asset.name}
                      <span className="block text-xs text-muted-foreground">
                        {t(`category.${asset.category}`)} · <Ltr>{asset.asset_code}</Ltr>
                        {asset.serial_number ? (
                          <>
                            {' · '}
                            <Ltr>{asset.serial_number}</Ltr>
                          </>
                        ) : null}
                      </span>
                    </th>
                    <td className={tdClasses}>
                      <AssetStatusBadge status={asset.status} />
                    </td>
                    <td className={tdClasses}>
                      {asset.current_employee_id ? (
                        <>
                          <Link href={PEOPLE_PATHS.employee(asset.current_employee_id)} className="text-primary underline-offset-4 hover:underline">
                            {directory.name(asset.current_employee_id) || t('common.unknownEmployee')}
                          </Link>
                          {asset.assigned_on ? (
                            <span className="block text-xs text-muted-foreground">{t('assets.since', { date: dates.civil(asset.assigned_on) })}</span>
                          ) : null}
                        </>
                      ) : (
                        <span className="text-muted-foreground">—</span>
                      )}
                    </td>
                    <td className={moneyClasses}>{asset.value === null ? '—' : <Money halalas={asset.value} />}</td>
                    <td className={tdClasses}>
                      <div className="flex flex-wrap gap-2">
                        {mayAssign && asset.status === 'AVAILABLE' ? (
                          <RowButton icon={UserPlusIcon} label={t('assets.assign')} onClick={() => setDialog({ kind: 'assign', asset })} />
                        ) : null}
                        {mayAssign && asset.status === 'ASSIGNED' ? (
                          <RowButton
                            icon={UndoIcon}
                            label={opening === asset.id ? t('common.loading') : t('assets.return')}
                            disabled={opening === asset.id}
                            onClick={() => void openReturn(asset)}
                          />
                        ) : null}
                        {mayManageAssets && asset.status !== 'RETIRED' ? (
                          <RowButton icon={PencilIcon} label={t('assets.edit')} onClick={() => setDialog({ kind: 'edit', asset })} />
                        ) : null}
                        {mayManageAssets && asset.status === 'AVAILABLE' ? (
                          <RowButton icon={ArchiveIcon} label={t('assets.retire')} onClick={() => setDialog({ kind: 'retire', asset })} />
                        ) : null}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {dialog?.kind === 'add' || dialog?.kind === 'edit' ? (
        <AssetDialog
          asset={dialog.kind === 'edit' ? dialog.asset : null}
          onClose={() => setDialog(null)}
          onSaved={(asset) => done(t(dialog.kind === 'edit' ? 'done.edited' : 'done.added', { name: asset.name }))}
        />
      ) : null}
      {dialog?.kind === 'assign' ? (
        <AssignDialog
          asset={dialog.asset}
          onClose={() => setDialog(null)}
          onSaved={(assignment) =>
            done(t('done.assigned', { name: assignment.asset_name, employee: directory.name(assignment.employee_id) || t('common.unknownEmployee') }))
          }
        />
      ) : null}
      {dialog?.kind === 'return' ? (
        <ReturnDialog
          assignment={dialog.assignment}
          onClose={() => setDialog(null)}
          onSaved={(assignment) => done(t(assignment.condition_in === 'LOST' ? 'done.lost' : 'done.returned', { name: assignment.asset_name }))}
        />
      ) : null}
      {dialog?.kind === 'retire' ? (
        <RetireDialog asset={dialog.asset} onClose={() => setDialog(null)} onSaved={(asset) => done(t('done.retired', { name: asset.name }))} />
      ) : null}
    </>
  );
}
