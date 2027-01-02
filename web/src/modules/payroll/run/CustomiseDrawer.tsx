import { RotateCcwIcon, SearchIcon } from 'lucide-react';
import { useState } from 'react';
import { ColumnPanel } from '@/components/common/ColumnPanel';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, Input } from '@/components/ui/field';
import type { ChangeOutcome } from '../calcSettings/calcSettingsApi';
import { isUnsure } from '../correctionModel';
import { type Band, type BandColumns, EXTRA_BAND, inBandOf, isPayInfo } from '../groupedTable';
import { type ColumnId, DEFAULT_VIEW, type ExtraColumn, type ItemColumn, type TableLayout, type TableView, extraOf, hidesEmpty, isFactColumn, isItemColumn, withoutLostSort } from '../tableView';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { CheckRow, DrawerSection } from './drawerParts';
import { SideDrawer } from './SideDrawer';
import { SplitSection, useSplitChoice } from './SplitChoice';

/** What the drawer changes; the rest of the view (its look, its order) is set elsewhere. */
type Draft = Pick<TableView, 'layout' | 'columns' | 'extra' | 'hidden' | 'hideEmpty' | 'dense'>;
/** `extra` and `hideEmpty` are those of the look on screen; the other look keeps its own. */
const draftOf = (view: TableView): Draft => ({ layout: view.layout, columns: view.columns, extra: extraOf(view), hidden: view.hidden, hideEmpty: hidesEmpty(view), dense: view.dense });
/** The same choice, whatever the order of what is hidden. */
const marked = (draft: Draft) => JSON.stringify({ ...draft, hidden: [...draft.hidden].sort() });

const toggled = <Id,>(list: readonly Id[], id: Id, on: boolean): Id[] => (on ? [...list.filter((one) => one !== id), id] : list.filter((one) => one !== id));

/**
 * What the run's table shows (T-0278 S4): how high its rows are, what is said about each employee, which pay items have a
 * column, and what stands beside the net. Nothing changes before it is saved; going back to the standard table does at
 * once. The columns added stand in the order they were ticked.
 */
export function CustomiseDrawer({
  view,
  offered,
  extraOffered,
  itemBands,
  labelOf,
  splitOf,
  onView,
  onSaid,
  onClose,
}: {
  view: TableView;
  /** Every column of the short table. */
  offered: readonly ColumnId[];
  /** What this run lets the reader add to the full table (only what the server sends). */
  extraOffered: readonly ExtraColumn[];
  /** Every item under its band, hidden or not. */
  itemBands: ReadonlyArray<Pick<BandColumns, 'band'> & { items: readonly ItemColumn[] }>;
  labelOf: (id: ColumnId) => string;
  /** The pay group whose way to show the differences the reader may change; null = none. */
  splitOf: string | null;
  onView: (next: TableView) => void;
  /** Said on the page once the drawer is closed. */
  onSaid: (message: string) => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const [draft, setDraft] = useState(() => draftOf(view));
  /** What is searched for among the columns. Nothing is chosen by it, and it goes with the drawer. */
  const [query, setQuery] = useState({ facts: '', pay: '' });
  const change = (next: Partial<Draft>) => setDraft((prev) => ({ ...prev, ...next }));
  const amongItems = itemBands.flatMap(({ band }) => inBandOf(band, extraOffered));
  const facts = extraOffered.filter((id) => isFactColumn(id) && !isPayInfo(id) && !amongItems.includes(id));
  const payInfo = extraOffered.filter(isPayInfo);
  const others: readonly ExtraColumn[] = extraOffered.filter((id) => EXTRA_BAND.includes(id));
  const beside = extraOffered.filter((id) => !isFactColumn(id) && !others.includes(id) && !amongItems.includes(id));
  const items = itemBands.flatMap((band) => band.items);
  const counted = (on: number, ids: readonly ExtraColumn[], of = on) => `${on + ids.filter((id) => draft.extra.includes(id)).length}/${of + ids.length}`;
  const split = useSplitChoice(splitOf);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<Extract<ChangeOutcome, { ok: false }> | null>(null);
  const viewChanged = marked(draft) !== marked(draftOf(view));
  /** Its part stands in the full table's choices only: a choice that is not on screen any more is not saved. */
  const splitPending = (split.changed || split.lost) && draft.layout === 'grouped';
  /** Every way out after a save without an answer says that it is not known what the group has. */
  const leave = (lost = split.lost) => {
    if (lost) onSaid(t('tools.customise.splitNotKnown'));
    onClose();
  };
  const save = (next: Draft, dropped = split.changed, lost = split.lost) => {
    if (dropped && !lost) onSaid(t('tools.customise.splitDropped'));
    const { extra, hideEmpty, ...rest } = next;
    onView(withoutLostSort({ ...view, ...rest, ...(view.design === 'old' ? { extraOld: extra, hideEmptyOld: hideEmpty } : { extra, hideEmpty }) }));
    leave(lost);
  };
  /** The setting of the group first: without it the drawer stays, with everything chosen in it. */
  async function saveAll() {
    if (splitPending) {
      setSaving(true);
      setFailure(null);
      const refused = await split.save();
      setSaving(false);
      if (refused) {
        setFailure(refused);
        return;
      }
      onSaid(t('tools.customise.splitSaved'));
    }
    // The save above was answered.
    const lost = split.lost && !splitPending;
    if (viewChanged) save(draft, split.changed && !splitPending, lost);
    else leave(lost);
  }
  const facing = facts.filter((id) => matches(query.facts, labelOf(id)));
  /** A group whose name is searched for stands there whole. */
  const payBands = itemBands
    .map(({ band, items: inBand }) => {
      const whole = matches(query.pay, t(`runPage.band.${band satisfies Band}`));
      const keep = <Id extends ColumnId>(ids: readonly Id[]) => (whole ? ids : ids.filter((id) => matches(query.pay, labelOf(id))));
      const beside = inBandOf(band, extraOffered);
      return { band, before: band === 'salary' ? keep(beside) : [], items: keep(inBand), after: band === 'insurance' ? keep(beside) : [], any: inBand.length > 0 };
    })
    .filter(({ before, items: own, after, any }) => any && before.length + own.length + after.length > 0);
  const extraRow = (id: ExtraColumn) => (
    <CheckRow key={id} name={`column-${id}`} label={labelOf(id)} checked={draft.extra.includes(id)} onChange={(on) => change({ extra: toggled(draft.extra, id, on) })} />
  );
  return (
    <SideDrawer
      title={t('tools.customise.title')}
      description={t('tools.customise.lead')}
      onClose={() => leave()}
      locked={saving}
      footer={
        <>
          <Button type="button" variant="outline" className="me-auto border-danger-fg text-danger-fg hover:text-danger-fg max-md:h-11" disabled={saving} onClick={() => save(draftOf({ ...DEFAULT_VIEW, design: view.design }))}>
            <RotateCcwIcon aria-hidden="true" />
            {t('tools.customise.reset')}
          </Button>
          <Button type="button" variant="outline" className="max-md:h-11" disabled={saving} onClick={() => leave()}>
            {t('tools.cancel')}
          </Button>
          <Button type="button" className="max-md:h-11" disabled={saving || (!viewChanged && !splitPending)} aria-busy={saving || undefined} onClick={() => void saveAll()}>
            {t('tools.customise.save')}
          </Button>
        </>
      }
    >
      {failure ? (
        failure.unread ? (
          <InlineMessage tone="danger" role="alert">
            {t('calc.unread')}
          </InlineMessage>
        ) : isUnsure(failure.failure) ? (
          <InlineMessage tone="warning" role="alert">
            {t('tools.customise.splitUnsure')}
          </InlineMessage>
        ) : (
          <SaveFailureMessage failure={failure.failure} denied={t('calc.denied')} />
        )
      ) : null}
      <DrawerSection title={t('tools.customise.rows')} hint={t('tools.customise.rowsHint')}>
        <LayoutChoice layout={draft.layout} onLayout={(layout) => change({ layout })} />
        {draft.layout === 'grouped' ? <CheckRow name="dense" label={t('tools.customise.dense')} checked={draft.dense} onChange={(dense) => change({ dense })} /> : null}
      </DrawerSection>
      {draft.layout === 'grouped' ? (
        <>
          {splitOf ? <SplitSection choice={split} /> : null}
          <DrawerSection title={t('runPage.band.employee')} count={counted(1, facts)}>
            <CheckRow name="column-employee" label={t('runPage.table.name')} checked fixed />
            {facts.length > 0 ? <ColumnSearch name="search-facts" of={t('runPage.band.employee')} value={query.facts} onValue={(next) => setQuery({ ...query, facts: next })} /> : null}
            {facing.map(extraRow)}
            {facts.length > 0 && facing.length === 0 ? <NoColumn /> : null}
          </DrawerSection>
          <DrawerSection title={t('tools.customise.pay')} hint={t('tools.customise.payHint')} count={counted(items.filter((id) => !draft.hidden.includes(id)).length, amongItems, items.length)}>
            <CheckRow name="hide-empty" label={t('tools.customise.hideEmpty')} hint={t('tools.customise.hideEmptyHint')} checked={draft.hideEmpty} onChange={(hideEmpty) => change({ hideEmpty })} />
            <ColumnSearch name="search-pay" of={t('tools.customise.pay')} value={query.pay} onValue={(next) => setQuery({ ...query, pay: next })} />
            {payBands.map(({ band, before, items: inBand, after }) => (
              <fieldset key={band} className="mt-3">
                <legend className="font-semibold">{t(`runPage.band.${band}`)}</legend>
                {before.map(extraRow)}
                {inBand.map((id) => (
                  <CheckRow key={id} name={`column-${id}`} label={labelOf(id)} checked={!draft.hidden.includes(id)} onChange={(on) => change({ hidden: toggled(draft.hidden, id, !on) })} />
                ))}
                {after.map(extraRow)}
              </fieldset>
            ))}
            {payBands.length === 0 ? <NoColumn /> : null}
            <p className="mt-2 text-sm text-muted-foreground">{t('tools.customise.payTotals')}</p>
          </DrawerSection>
          {payInfo.length > 0 ? (
            <DrawerSection title={t('runPage.band.payInfo')} count={counted(0, payInfo)}>
              {payInfo.map(extraRow)}
            </DrawerSection>
          ) : null}
          {others.length > 0 ? (
            <DrawerSection title={t('runPage.band.extra')} count={counted(0, others)}>
              {others.map(extraRow)}
            </DrawerSection>
          ) : null}
          <DrawerSection title={t('tools.customise.summary')} count={counted(1, beside)}>
            <CheckRow name="column-net" label={labelOf('net')} checked fixed />
            {beside.map(extraRow)}
          </DrawerSection>
        </>
      ) : (
        <ColumnPanel
          columns={draft.columns}
          offered={offered}
          labelOf={labelOf}
          hiddenGroups={[
            { key: 'allowances', label: t('view.itemsOf.allowances'), has: (id) => isItemColumn(id) && id.startsWith('EARNING:') },
            { key: 'deductions', label: t('view.itemsOf.deductions'), has: (id) => isItemColumn(id) && id.startsWith('DEDUCTION:') },
          ]}
          onChange={(columns) => change({ columns })}
          onReset={() => change({ columns: DEFAULT_VIEW.columns })}
        />
      )}
    </SideDrawer>
  );
}

/** The label without the small letters' case and the spaces around what was typed. */
const matches = (query: string, label: string) => label.toLowerCase().includes(query.trim().toLowerCase());

function ColumnSearch({ name, of, value, onValue }: { name: string; /** The part of the drawer it searches in. */ of: string; value: string; onValue: (next: string) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <div className="relative my-2">
      <SearchIcon className="pointer-events-none absolute inset-y-0 start-3 my-auto size-4" aria-hidden="true" />
      <Input type="search" name={name} className="ps-9 max-md:h-11" aria-label={`${t('tools.customise.search')}: ${of}`} placeholder={t('tools.customise.search')} value={value} onChange={(event) => onValue(event.target.value)} />
    </div>
  );
}

function NoColumn() {
  const { t } = usePayrollTranslation();
  return <p role="status" className="my-2 text-sm text-muted-foreground">{t('tools.customise.noColumn')}</p>;
}

/** Every item a column, or the short table with the totals (T-0235). */
function LayoutChoice({ layout, onLayout }: { layout: TableLayout; onLayout: (next: TableLayout) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <fieldset className="flex flex-wrap items-center gap-x-6">
      <legend className="sr-only">{t('wide.layout.label')}</legend>
      {(['grouped', 'compact'] as const).map((key) => (
        <label key={key} className="flex min-h-8 cursor-pointer items-center gap-3 text-sm max-md:min-h-11">
          <input type="radio" name="layout" className="size-4 accent-primary" checked={layout === key} onChange={() => onLayout(key)} />
          {t(`wide.layout.${key}`)}
        </label>
      ))}
    </fieldset>
  );
}
