import { CircleCheckIcon, SearchXIcon } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FilterTabs, LoadMore } from '@/modules/approvals/approvalsUi';
import { BulkDialog } from './SheetDialogs';
import { ItemRow } from './ItemRow';
import { type ItemQuery, SHEET_MAX, sheetApi } from './sheetApi';
import { type ActionCode, BULK_ACTIONS, DECIDE_TYPES, REFUSAL_CODES, countOf, isBulkRow, itemKey, toDecision } from './sheetModel';
import type { SheetItem, SheetItemGroup, SheetItemState, SheetItemType, SheetOpinionCode } from './sheetTypes';
import { useFollowChanges, useSheet, useSheetAccess, useSheetList } from './sheetUi';
import { useItemActions } from './useItemActions';
import { useSheetTranslation } from './useSheetTranslation';

const OPINIONS: readonly SheetOpinionCode[] = ['DID_NOT_ATTEND', 'WORKED_OR_EXCUSED', 'ASSIGNED', 'NOT_ASSIGNED'];
const SEARCH_DELAY_MS = 300;

/** A search box that waits until typing stops. */
export function useTyped() {
  const [typed, setTyped] = useState('');
  const [query, setQuery] = useState('');
  useEffect(() => {
    const id = window.setTimeout(() => setQuery(typed.trim()), SEARCH_DELAY_MS);
    return () => window.clearTimeout(id);
  }, [typed]);
  const clear = () => {
    setTyped('');
    setQuery('');
  };
  return { typed, setTyped, query, clear };
}

export interface UnitOption {
  readonly id: string;
  readonly name: string;
}

export function SearchAndUnit({
  typed,
  onType,
  unit,
  onUnit,
  units,
}: {
  typed: string;
  onType: (value: string) => void;
  unit: string;
  onUnit: (id: string) => void;
  units: readonly UnitOption[];
}) {
  const { t } = useSheetTranslation();
  return (
    <>
      <Field label={t('filter.search')} className="w-full sm:w-56">
        {(control) => <Input {...control} type="search" maxLength={100} value={typed} onChange={(event) => onType(event.target.value)} />}
      </Field>
      {units.length > 0 ? (
        <Field label={t('filter.unit')} className="w-full sm:w-48">
          {(control) => (
            <Select {...control} value={unit} onChange={(event) => onUnit(event.target.value)}>
              <option value="">{t('filter.allUnits')}</option>
              {units.map((option) => (
                <option key={option.id} value={option.id}>
                  {option.name}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
    </>
  );
}

/**
 * The rows of one group: «يحتاج قرارك» (chips by type, filters, bulk) or «محسوب حسب سياسة الشركة».
 * A settled row leaves the list at once, the focus goes to the next one, and nothing else moves.
 */
export function ItemsSection({ group, units }: { group: SheetItemGroup; units: readonly UnitOption[] }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheetKey, sheet, changed, say, openPerson, footer } = useSheet();
  const { canDecide, reviews, confirms } = useSheetAccess();
  const isConfirmed = sheet.status === 'CONFIRMED';
  const policy = group === 'POLICY';
  const source = `items-${group}`;
  const rootRef = useRef<HTMLDivElement>(null);
  const search = useTyped();
  const [type, setType] = useState<SheetItemType | 'ALL'>('ALL');
  const [unit, setUnit] = useState('');
  const [opinion, setOpinion] = useState<SheetOpinionCode | ''>('');
  const [sort, setSort] = useState<'DATE' | 'EMPLOYEE'>('DATE');
  const [status, setStatus] = useState<SheetItemState | ''>(policy ? '' : 'OPEN');
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [bulk, setBulk] = useState<ActionCode | null>(null);
  const [gathering, setGathering] = useState(false);

  const query: ItemQuery = {
    ...(type === 'ALL' ? { group } : { type }),
    state: status || undefined,
    org_unit_id: unit || undefined,
    opinion: opinion || undefined,
    q: search.query || undefined,
    sort: sort === 'DATE' ? undefined : sort,
  };
  const list = useSheetList<SheetItem>((page) => sheetApi.items(client, sheetKey, { ...query, ...page }), [
    client,
    sheetKey.entity,
    sheetKey.month,
    sheetKey.group,
    JSON.stringify(query),
  ]);
  const { update, refresh } = list;
  useFollowChanges(source, refresh);
  const rows = useMemo(() => (list.state.status === 'ready' ? list.state.rows : []), [list.state]);
  const total = list.state.status === 'ready' ? (list.state.total ?? rows.length) : 0;

  const focusRow = useCallback((key: string | null) => {
    // After the render that removed the row or enabled its buttons again.
    window.setTimeout(() => {
      const root = rootRef.current;
      const row = key ? [...(root?.querySelectorAll<HTMLElement>('[data-row]') ?? [])].find((el) => el.dataset.row === key) : null;
      (row?.querySelector<HTMLElement>('[data-main]') ?? row?.querySelector<HTMLElement>('button') ?? root)?.focus();
    }, 0);
  }, []);

  const remove = (gone: ReadonlySet<string>) => {
    update((items) => items.filter((item) => !gone.has(itemKey(item))));
    setPicked((prev) => new Set([...prev].filter((key) => !gone.has(key))));
  };

  const actions = useItemActions({
    source,
    focusRow,
    onFresh: (fresh) => update((items) => items.map((item) => (itemKey(item) === itemKey(fresh) ? fresh : item))),
    onSettled: (item, again) => {
      const key = itemKey(item);
      const index = rows.findIndex((row) => itemKey(row) === key);
      const next = rows[index + 1] ?? rows[index - 1];
      if (!again && status === 'OPEN') {
        remove(new Set([key]));
        focusRow(next ? itemKey(next) : null);
      } else {
        void refresh().then(() => focusRow(key));
      }
    },
  });

  const filtered = type !== 'ALL' || unit !== '' || opinion !== '' || search.query !== '' || status !== (policy ? '' : 'OPEN');
  function clearFilters() {
    setType('ALL');
    setUnit('');
    setOpinion('');
    setStatus(policy ? '' : 'OPEN');
    search.clear();
  }
  function choose<T>(set: (value: T) => void) {
    return (value: T) => {
      set(value);
      setPicked(new Set());
    };
  }

  // --- several rows at once ----------------------------------------------------------------------

  const bulkType: SheetItemType | null = policy ? 'POLICY' : type === 'ALL' ? null : type;
  const bulkActions = (bulkType && canDecide && status !== 'DECIDED' && BULK_ACTIONS[bulkType]) || [];
  const selectable = rows.filter((item) => isBulkRow(item) && !actions.notes.get(itemKey(item))?.gone);
  const chosen = selectable.filter((item) => picked.has(itemKey(item)));
  const onSelect = useCallback((item: SheetItem, on: boolean) => {
    setPicked((prev) => {
      const next = new Set(prev);
      if (on) next.add(itemKey(item));
      else next.delete(itemKey(item));
      return next;
    });
  }, []);
  const pickAll = (items: readonly SheetItem[]) => setPicked(new Set(items.filter(isBulkRow).slice(0, SHEET_MAX).map(itemKey)));

  async function pickEverything() {
    setGathering(true);
    const all = rows.length >= Math.min(total, SHEET_MAX) ? rows : await list.readMost();
    setGathering(false);
    if (all) pickAll(all);
  }

  async function saveBulk(action: ActionCode, reason: string): Promise<ApiFailure | null> {
    const sent = chosen.slice(0, SHEET_MAX);
    say(null);
    sent.forEach((item) => actions.setNote(itemKey(item), null));
    const decisions = sent.map((item) => toDecision(item, action, { reason }));
    const outcome = await callApi(() => sheetApi.decide(client, sheetKey, decisions));
    let results: Array<{ code: string | null; id: string | null }>;
    if (outcome.ok) {
      results = outcome.data.results.map((result) => ({ code: result.code, id: result.decision_id }));
    } else {
      // One decision alone is refused as the call itself.
      const code = outcome.failure.details[0]?.code;
      if (code === 'SHEET_CONFIRMED') changed(source);
      if (sent.length !== 1 || !code || code === 'SHEET_CONFIRMED' || !REFUSAL_CODES.has(code)) return outcome.failure;
      results = [{ code, id: null }];
    }
    const saved = new Set<string>();
    const ids: string[] = [];
    results.forEach((result, index) => {
      const item = sent[index];
      if (!item) return;
      const key = itemKey(item);
      if (result.id) {
        saved.add(key);
        ids.push(result.id);
      } else {
        actions.setNote(key, { code: result.code ?? 'other', action, gone: false });
      }
    });
    const refused = sent.length - saved.size;
    setBulk(null);
    if (status === 'OPEN') remove(saved);
    else setPicked((prev) => new Set([...prev].filter((key) => !saved.has(key))));
    // The refused rows are shown as they are now; in an untouched list nothing needs reading again.
    if (refused > 0 || status !== 'OPEN') void refresh();
    say(
      refused === 0
        ? { tone: 'success', text: t('saved.bulk', { saved: saved.size }), undo: ids }
        : { tone: 'warning', text: t('saved.bulkPart', { saved: saved.size, refused }), undo: ids },
    );
    if (saved.size > 0) changed(source, sent.reduce((n, item) => (saved.has(itemKey(item)) && item.state === 'OPEN' ? n - 1 : n), 0));
    focusRow(null);
    return null;
  }

  const chips = [
    { key: 'ALL' as const, label: t('chip', { label: t('type.ALL'), n: sheet.counts.open_items }) },
    ...DECIDE_TYPES.filter((code) => countOf(sheet.counts, code) > 0 || code === type).map((code) => ({
      key: code,
      label: t('chip', { label: t(`type.${code}`), n: countOf(sheet.counts, code) }),
    })),
  ];
  const nothingOpen = !filtered && !policy;

  return (
    <div ref={rootRef} tabIndex={-1} className="outline-none">
      {policy ? null : <FilterTabs label={t('filter.types')} tabs={chips} value={type as 'ALL'} onChange={choose(setType)} />}
      <div className="mb-4 flex flex-wrap items-end gap-3">
        <SearchAndUnit typed={search.typed} onType={choose(search.setTyped)} unit={unit} onUnit={choose(setUnit)} units={units} />
        {policy ? null : (
          <Field label={t('filter.opinion')} className="w-full sm:w-48">
            {(control) => (
              <Select {...control} value={opinion} onChange={(event) => choose(setOpinion)(event.target.value as SheetOpinionCode | '')}>
                <option value="">{t('filter.allOpinions')}</option>
                {OPINIONS.map((code) => (
                  <option key={code} value={code}>
                    {t(`opinion.${code}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        )}
        {reviews ? null : (
          <Field label={t('filter.state')} className="w-full sm:w-48">
            {(control) => (
              <Select {...control} value={status} onChange={(event) => choose(setStatus)(event.target.value as SheetItemState | '')}>
                {policy ? (
                  <>
                    <option value="">{t('filter.anyState')}</option>
                    <option value="DECIDED">{t('effect.waived')}</option>
                  </>
                ) : (
                  <>
                    <option value="OPEN">{t('filter.OPEN')}</option>
                    <option value="DECIDED">{t('filter.DECIDED')}</option>
                    <option value="SETTLED">{t('filter.SETTLED')}</option>
                  </>
                )}
              </Select>
            )}
          </Field>
        )}
        <Field label={t('filter.sort')} className="w-full sm:w-40">
          {(control) => (
            <Select {...control} value={sort} onChange={(event) => setSort(event.target.value as 'DATE' | 'EMPLOYEE')}>
              <option value="DATE">{t('filter.byDate')}</option>
              <option value="EMPLOYEE">{t('filter.byEmployee')}</option>
            </Select>
          )}
        </Field>
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : rows.length === 0 ? (
        filtered ? (
          <EmptyState
            icon={SearchXIcon}
            title={t('empty.filterTitle')}
            description={t('empty.filter')}
            action={
              <Button type="button" variant="outline" onClick={clearFilters}>
                {t('filter.clear')}
              </Button>
            }
          />
        ) : (
          <EmptyState
            icon={CircleCheckIcon}
            title={t(policy ? 'open.nonePolicy' : isConfirmed ? 'open.noneConfirmed' : reviews ? 'open.noneReview' : 'open.none')}
            description={nothingOpen && canDecide ? t(confirms ? 'open.noneBody' : 'open.noneHint') : undefined}
          />
        )
      ) : (
        <>
          <div className="mb-2 flex min-h-(--control-height) flex-wrap items-center gap-x-4 gap-y-1 text-sm">
            {bulkActions.length > 0 && selectable.length > 0 ? (
              <label className="flex min-h-(--control-height) items-center gap-3 ps-4">
                <input
                  type="checkbox"
                  className="size-4 accent-primary"
                  checked={chosen.length === selectable.length}
                  ref={(element) => {
                    if (element) element.indeterminate = chosen.length > 0 && chosen.length < selectable.length;
                  }}
                  onChange={(event) => (event.target.checked ? pickAll(selectable) : setPicked(new Set()))}
                />
                {t('bulk.pickShown')}
              </label>
            ) : canDecide && !policy && type === 'ALL' && status === 'OPEN' ? (
              <p className="text-xs text-muted-foreground">{t('bulk.oneType')}</p>
            ) : null}
            <p role="status" className="ms-auto text-muted-foreground">
              {t('decide.shown', { shown: rows.length, total })}
            </p>
          </div>
          <ul className="rounded-card border border-border bg-card">
            {rows.map((item) => {
              const key = itemKey(item);
              return (
                <ItemRow
                  key={key}
                  item={item}
                  note={actions.notes.get(key)}
                  busy={actions.busy === key}
                  run={actions.run}
                  giveOpinion={actions.giveOpinion}
                  selected={picked.has(key)}
                  onSelect={bulkActions.length > 0 ? onSelect : undefined}
                  onOpenPerson={openPerson}
                />
              );
            })}
          </ul>
          <LoadMore hasMore={list.state.cursor !== null} loading={list.more.busy} failure={list.more.failure} onClick={() => void list.loadMore()} />
        </>
      )}
      {footer && chosen.length > 0
        ? createPortal(
            <div role="group" aria-label={t('bulk.bar')} className="flex flex-wrap items-center gap-2">
              <p role="status" className="text-sm font-semibold">
                {t('bulk.selected', { n: chosen.length })}
              </p>
              {chosen.length < selectable.length || rows.length < Math.min(total, SHEET_MAX) ? (
                <Button type="button" size="sm" variant="link" disabled={gathering} onClick={() => void pickEverything()}>
                  {total > SHEET_MAX ? t('bulk.first', { n: SHEET_MAX }) : t('bulk.all', { n: total })}
                </Button>
              ) : null}
              {total > SHEET_MAX ? <p className="text-xs text-muted-foreground">{t('bulk.max')}</p> : null}
              <div className="ms-auto flex flex-wrap gap-2">
                {bulkActions.map((action, index) => (
                  <Button
                    key={action}
                    type="button"
                    size="sm"
                    className="max-sm:h-11"
                    variant={index === 0 ? 'default' : 'outline'}
                    onClick={() => setBulk(action)}
                  >
                    {t(`act.${action}`)}
                  </Button>
                ))}
                <Button type="button" size="sm" variant="ghost" className="max-sm:h-11" onClick={() => setPicked(new Set())}>
                  {t('bulk.clear')}
                </Button>
              </div>
            </div>,
            footer,
          )
        : null}
      {bulk ? (
        <BulkDialog items={chosen.slice(0, SHEET_MAX)} action={bulk} onClose={() => setBulk(null)} onSave={(reason) => saveBulk(bulk, reason)} />
      ) : null}
      {actions.dialog}
    </div>
  );
}
