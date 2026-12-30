import { RotateCcwIcon } from 'lucide-react';
import { useState } from 'react';
import { ColumnPanel } from '@/components/common/ColumnPanel';
import { Button } from '@/components/ui/button';
import { type Band, type BandColumns } from '../groupedTable';
import { type ColumnId, DEFAULT_VIEW, type ExtraColumn, type ItemColumn, type TableLayout, type TableView, extraOf, isFactColumn, isItemColumn, withoutLostSort } from '../tableView';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { CheckRow, DrawerSection } from './drawerParts';
import { SideDrawer } from './SideDrawer';

/** What the drawer changes; the rest of the view (its look, its order) is set elsewhere. */
type Draft = Pick<TableView, 'layout' | 'columns' | 'extra' | 'hidden' | 'hideEmpty' | 'dense'>;
/** `extra` = what stands beside the items in the look on screen; the other look keeps its own. */
const draftOf = (view: TableView): Draft => ({ layout: view.layout, columns: view.columns, extra: extraOf(view), hidden: view.hidden, hideEmpty: view.hideEmpty, dense: view.dense });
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
  incomplete,
  labelOf,
  onView,
  onClose,
}: {
  view: TableView;
  /** Every column of the short table. */
  offered: readonly ColumnId[];
  /** What this run lets the reader add to the full table (only what the server sends). */
  extraOffered: readonly ExtraColumn[];
  /** Every item under its band, hidden or not. */
  itemBands: ReadonlyArray<Pick<BandColumns, 'band'> & { items: readonly ItemColumn[] }>;
  /** The company may have more items than this reader is told. */
  incomplete: boolean;
  labelOf: (id: ColumnId) => string;
  onView: (next: TableView) => void;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const [draft, setDraft] = useState(() => draftOf(view));
  const change = (next: Partial<Draft>) => setDraft((prev) => ({ ...prev, ...next }));
  /** In the new look the days paid stand in the salary group, and the employer's share in the one of the insurance. */
  const inBandOf = (band: Band) => extraOffered.filter((id) => (band === 'salary' && id === 'workDays') || (band === 'insurance' && id === 'employer'));
  const amongItems = itemBands.flatMap(({ band }) => inBandOf(band));
  const facts = extraOffered.filter((id) => isFactColumn(id) && id !== 'payment' && !amongItems.includes(id));
  const payInfo = extraOffered.filter((id) => id === 'payment');
  const others: readonly ExtraColumn[] = extraOffered.filter((id) => id === 'diff' || id === 'payslip');
  const beside = extraOffered.filter((id) => !isFactColumn(id) && !others.includes(id) && !amongItems.includes(id));
  const items = itemBands.flatMap((band) => band.items);
  const counted = (on: number, ids: readonly ExtraColumn[], of = on) => `${on + ids.filter((id) => draft.extra.includes(id)).length}/${of + ids.length}`;
  const save = (next: Draft) => {
    const { extra, ...rest } = next;
    onView(withoutLostSort({ ...view, ...rest, ...(view.design === 'old' ? { extraOld: extra } : { extra }) }));
    onClose();
  };
  const extraRow = (id: ExtraColumn) => (
    <CheckRow key={id} name={`column-${id}`} label={labelOf(id)} checked={draft.extra.includes(id)} onChange={(on) => change({ extra: toggled(draft.extra, id, on) })} />
  );
  return (
    <SideDrawer
      title={t('tools.customise.title')}
      description={t('tools.customise.lead')}
      onClose={onClose}
      footer={
        <>
          <Button type="button" variant="outline" className="me-auto border-danger-fg text-danger-fg hover:text-danger-fg max-md:h-11" onClick={() => save(draftOf({ ...DEFAULT_VIEW, design: view.design }))}>
            <RotateCcwIcon aria-hidden="true" />
            {t('tools.customise.reset')}
          </Button>
          <Button type="button" variant="outline" className="max-md:h-11" onClick={onClose}>
            {t('tools.cancel')}
          </Button>
          <Button type="button" className="max-md:h-11" disabled={marked(draft) === marked(draftOf(view))} onClick={() => save(draft)}>
            {t('tools.customise.save')}
          </Button>
        </>
      }
    >
      <DrawerSection title={t('tools.customise.rows')} hint={t('tools.customise.rowsHint')}>
        <LayoutChoice layout={draft.layout} onLayout={(layout) => change({ layout })} />
        {draft.layout === 'grouped' ? <CheckRow name="dense" label={t('tools.customise.dense')} checked={draft.dense} onChange={(dense) => change({ dense })} /> : null}
      </DrawerSection>
      {draft.layout === 'grouped' ? (
        <>
          <DrawerSection title={t('runPage.band.employee')} count={counted(1, facts)}>
            <CheckRow name="column-employee" label={t('runPage.table.name')} checked fixed />
            {facts.map(extraRow)}
          </DrawerSection>
          <DrawerSection title={t('tools.customise.pay')} hint={t('tools.customise.payHint')} count={counted(items.filter((id) => !draft.hidden.includes(id)).length, amongItems, items.length)}>
            <CheckRow name="hide-empty" label={t('tools.customise.hideEmpty')} hint={t('tools.customise.hideEmptyHint')} checked={draft.hideEmpty} onChange={(hideEmpty) => change({ hideEmpty })} />
            {itemBands.map(({ band, items: inBand }) =>
              inBand.length > 0 ? (
                <fieldset key={band} className="mt-3">
                  <legend className="font-semibold">{t(`runPage.band.${band satisfies Band}`)}</legend>
                  {band === 'salary' ? inBandOf(band).map(extraRow) : null}
                  {inBand.map((id) => (
                    <CheckRow key={id} name={`column-${id}`} label={labelOf(id)} checked={!draft.hidden.includes(id)} onChange={(on) => change({ hidden: toggled(draft.hidden, id, !on) })} />
                  ))}
                  {band === 'insurance' ? inBandOf(band).map(extraRow) : null}
                </fieldset>
              ) : null,
            )}
            <p className="mt-2 text-sm text-muted-foreground">{t('tools.customise.payTotals')}</p>
            {incomplete ? <p className="mt-2 text-sm text-muted-foreground">{t('tools.customise.incomplete')}</p> : null}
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
