import { PackageIcon, PlusIcon, SearchIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FilterTabs, LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import { useNarrow } from '@/modules/approvals/designer/designerUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { useAssetSteps } from './assetSteps';
import { custodyApi } from './custodyApi';
import { stateOf } from './custodyModel';
import type { Asset, AssetState } from './custodyTypes';
import { AssetStateBadge, CustodyTabs, ItemDetails, Money, moneyClasses, tdClasses, thClasses, useTypeName } from './custodyUi';
import { CUSTODY_PATHS } from './paths';
import { useCustodyTranslation } from './useCustodyTranslation';

type Filter = 'ALL' | AssetState;
const FILTERS: Filter[] = ['ALL', 'AVAILABLE', 'ASSIGNED', 'MAINTENANCE', 'LOST', 'RETIRED'];
/** The server takes at most this many characters. */
const SEARCH_MAX = 100;

/**
 * `/custody/assets`: the company's custody catalogue (laptops, phones, vehicles, cards …) with the current
 * holder; by state, type, number or name.
 */
export function AssetsPage() {
  const { t } = useCustodyTranslation();
  const client = useApiClient();
  const narrow = useNarrow();
  const typeName = useTypeName();
  const directory = useEmployeeDirectory();
  const [filter, setFilter] = useState<Filter>('ALL');
  const [typeId, setTypeId] = useState('');
  const [typed, setTyped] = useState('');
  const [text, setText] = useState('');
  const types = useApiLoad(() => custodyApi.types(client), [client]);
  const list = usePaged(
    (cursor) => custodyApi.listAssets(client, { state: filter === 'ALL' ? undefined : filter, type_id: typeId, q: text, cursor }),
    [client, filter, typeId, text],
  );
  const steps = useAssetSteps(list.reload);
  const filtered = filter !== 'ALL' || typeId !== '' || text !== '';
  const caption = t('assets.caption');
  return (
    <>
      <PageHeader
        title={t('assets.title')}
        subtitle={t('assets.subtitle')}
        actions={
          steps.add ? (
            <Button type="button" onClick={steps.add}>
              <PlusIcon aria-hidden="true" />
              {t('assets.add')}
            </Button>
          ) : null
        }
      />
      <CustodyTabs current={CUSTODY_PATHS.assets} />
      {steps.notice}
      <form
        role="search"
        aria-label={t('assets.search')}
        className="mb-4 flex flex-wrap items-end gap-3"
        onSubmit={(event) => {
          event.preventDefault();
          setText(typed.trim());
        }}
      >
        <div className="min-w-0 flex-1 basis-56 sm:max-w-sm">
          <Field label={t('assets.searchLabel')}>
            {(control) => (
              <Input
                {...control}
                type="search"
                name="q"
                maxLength={SEARCH_MAX}
                value={typed}
                onChange={(event) => {
                  setTyped(event.target.value);
                  // Emptied: the whole list again, without a button.
                  if (event.target.value === '') setText('');
                }}
              />
            )}
          </Field>
        </div>
        <Button type="submit" variant="outline">
          <SearchIcon aria-hidden="true" />
          {t('assets.searchButton')}
        </Button>
        {types.state.status === 'ready' ? (
          <div className="min-w-0 flex-1 basis-48 sm:max-w-60">
            <Field label={t('type.label')}>
              {(control) => (
                <Select {...control} name="type_id" value={typeId} onChange={(event) => setTypeId(event.target.value)}>
                  <option value="">{t('type.all')}</option>
                  {types.state.status === 'ready'
                    ? types.state.data.items.map((type) => (
                        <option key={type.id} value={type.id}>
                          {typeName(type)}
                        </option>
                      ))
                    : null}
                </Select>
              )}
            </Field>
          </div>
        ) : null}
      </form>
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
        <EmptyState icon={PackageIcon} title={t(filtered ? 'assets.emptyFiltered' : 'assets.emptyTitle')} description={t(filtered ? 'assets.emptyFilteredHint' : 'assets.empty')} />
      ) : (
        <>
          {narrow ? (
            <ul aria-label={caption} className="flex flex-col gap-3">
              {list.items.map((asset) => (
                <li key={asset.id} className="flex min-w-0 flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <AssetName asset={asset} />
                    <AssetStateBadge state={stateOf(asset)} />
                  </div>
                  <Holder asset={asset} name={directory.name} />
                  <div className="flex flex-wrap gap-2 empty:hidden">{steps.actions(asset)}</div>
                </li>
              ))}
            </ul>
          ) : (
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
                        <AssetName asset={asset} />
                      </th>
                      <td className={tdClasses}>
                        <AssetStateBadge state={stateOf(asset)} />
                      </td>
                      <td className={tdClasses}>{asset.current_employee_id ? <Holder asset={asset} name={directory.name} /> : <span className="text-muted-foreground">—</span>}</td>
                      <td className={moneyClasses}>{asset.value === null ? '—' : <Money halalas={asset.value} />}</td>
                      <td className={tdClasses}>
                        <div className="flex flex-wrap gap-2">{steps.actions(asset)}</div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </TableRegion>
          )}
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {steps.dialogs}
    </>
  );
}

function AssetName({ asset }: { asset: Asset }) {
  return (
    <span className="min-w-0">
      <Link href={CUSTODY_PATHS.asset(asset.id)} className="font-medium text-primary underline-offset-4 wrap-anywhere hover:underline">
        {asset.name}
      </Link>
      <span className="block text-xs font-normal text-muted-foreground">
        <ItemDetails item={asset} />
      </span>
    </span>
  );
}

/** Who has it, and since when. Nothing while nobody has it. */
function Holder({ asset, name }: { asset: Asset; name: (id: string) => string }) {
  const { t } = useCustodyTranslation();
  const dates = useDateFormatters();
  if (!asset.current_employee_id) return null;
  return (
    <span>
      <Link href={`${PEOPLE_PATHS.employee(asset.current_employee_id)}?tab=custody`} className="text-primary underline-offset-4 hover:underline">
        {name(asset.current_employee_id) || t('common.unknownEmployee')}
      </Link>
      {asset.assigned_on ? <span className="block text-xs text-muted-foreground">{t('assets.since', { date: dates.civil(asset.assigned_on) })}</span> : null}
    </span>
  );
}
