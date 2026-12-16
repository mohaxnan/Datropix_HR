import { ArchiveIcon, ArrowLeftRightIcon, PackageIcon, PencilIcon, PlusIcon, UndoIcon, UserPlusIcon, WrenchIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { AssetDialog, MaintenanceDialog, RetireDialog } from './CustodyDialogs';
import { AssignDialog, ReturnDialog, TransferDialog } from './MovementDialogs';
import { custodyApi } from './custodyApi';
import { maintenanceOf, returnedText, stateOf } from './custodyModel';
import type { Asset, AssetState, Assignment } from './custodyTypes';
import { AssetStateBadge, ItemDetails, Money, RowButton, moneyClasses, tdClasses, thClasses } from './custodyUi';
import { useCustodyTranslation } from './useCustodyTranslation';

type Filter = 'ALL' | AssetState;
const FILTERS: Filter[] = ['ALL', 'AVAILABLE', 'ASSIGNED', 'MAINTENANCE', 'LOST', 'RETIRED'];

type Dialog =
  | { kind: 'add' }
  | { kind: 'edit'; asset: Asset }
  | { kind: 'assign'; asset: Asset }
  | { kind: 'return' | 'transfer'; assignment: Assignment }
  | { kind: 'retire' | 'maintenance'; asset: Asset };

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
  const list = usePaged((cursor) => custodyApi.listAssets(client, { state: filter === 'ALL' ? undefined : filter, cursor }), [client, filter]);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [opening, setOpening] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  // His own item: another officer takes it back (the server refuses OWN_CUSTODY).
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const mayManageAssets = can(PERMISSION.custodyAssetManage);
  const mayAssign = can(PERMISSION.custodyAssignmentManage);

  const done = (text: string) => {
    setDialog(null);
    setNotice(text);
    list.reload();
  };

  /** A refused action means the list is out of date. */
  const close = (stale?: boolean) => {
    setDialog(null);
    if (stale) list.reload();
  };

  async function openMovement(kind: 'return' | 'transfer', asset: Asset) {
    if (!asset.current_assignment_id) return;
    setOpening(`${kind}-${asset.id}`);
    setFailure(null);
    const outcome = await callApi(() => custodyApi.getAssignment(client, asset.current_assignment_id!));
    setOpening(null);
    if (outcome.ok) setDialog({ kind, assignment: outcome.data });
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
        tabs={FILTERS.map((key) => ({ key, label: key === 'ALL' ? t('assets.all') : t(`assetState.${key}`) }))}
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
                        <ItemDetails item={asset} />
                      </span>
                    </th>
                    <td className={tdClasses}>
                      <AssetStateBadge state={stateOf(asset)} />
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
                        {mayAssign && stateOf(asset) === 'AVAILABLE' ? (
                          <RowButton icon={UserPlusIcon} label={t('assets.assign')} onClick={() => setDialog({ kind: 'assign', asset })} />
                        ) : null}
                        {mayAssign && stateOf(asset) === 'ASSIGNED' ? (
                          asset.current_employee_id === myId ? (
                            <p className="max-w-60 text-xs text-muted-foreground">{t('own.note')}</p>
                          ) : (
                            (['return', 'transfer'] as const).map((kind) => (
                              <RowButton
                                key={kind}
                                icon={kind === 'return' ? UndoIcon : ArrowLeftRightIcon}
                                label={opening === `${kind}-${asset.id}` ? t('common.loading') : t(`assets.${kind}`)}
                                disabled={opening !== null}
                                onClick={() => void openMovement(kind, asset)}
                              />
                            ))
                          )
                        ) : null}
                        {mayManageAssets && stateOf(asset) !== 'RETIRED' ? (
                          <RowButton icon={PencilIcon} label={t('assets.edit')} onClick={() => setDialog({ kind: 'edit', asset })} />
                        ) : null}
                        {mayManageAssets && maintenanceOf(stateOf(asset)) ? (
                          <RowButton
                            icon={WrenchIcon}
                            label={t(`maintenance.${maintenanceOf(stateOf(asset))!}.open`)}
                            onClick={() => setDialog({ kind: 'maintenance', asset })}
                          />
                        ) : null}
                        {mayManageAssets && !['ASSIGNED', 'RETIRED'].includes(stateOf(asset)) ? (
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
          onClose={close}
          onSaved={(assignment) =>
            done(t('done.assigned', { name: assignment.asset_name, employee: directory.name(assignment.employee_id) || t('common.unknownEmployee') }))
          }
        />
      ) : null}
      {dialog?.kind === 'return' ? (
        <ReturnDialog
          assignment={dialog.assignment}
          onClose={close}
          onSaved={(assignment) => done(t(returnedText(assignment), { name: assignment.asset_name }))}
        />
      ) : null}
      {dialog?.kind === 'transfer' ? (
        <TransferDialog
          assignment={dialog.assignment}
          onClose={close}
          onSaved={(opened) => done(t('done.transferred', { name: opened.asset_name, employee: directory.name(opened.employee_id) || t('common.unknownEmployee') }))}
        />
      ) : null}
      {dialog?.kind === 'maintenance' ? (
        <MaintenanceDialog asset={dialog.asset} onClose={close} onSaved={(asset) => done(t(stateOf(asset) === 'AVAILABLE' ? 'done.inStock' : 'done.maintenance', { name: asset.name }))} />
      ) : null}
      {dialog?.kind === 'retire' ? (
        <RetireDialog asset={dialog.asset} onClose={() => setDialog(null)} onSaved={(asset) => done(t('done.retired', { name: asset.name }))} />
      ) : null}
    </>
  );
}
