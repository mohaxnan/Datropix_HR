import { ChevronLeftIcon, ChevronRightIcon, LockIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@/components/ui/button';
import { movedColumn, withColumn } from '@/lib/columnOrder';
import { CheckboxField } from '@/modules/approvals/approvalsUi';

/**
 * Which columns a table shows and in which order: the shown ones, each with its two arrows, and below them
 * the hidden ones. Used by the salary table (T-0201) and the employee list (T-0210).
 */
export function ColumnPanel<Id extends string>({
  columns,
  offered,
  labelOf,
  hiddenGroups,
  footnote,
  onChange,
  onReset,
}: {
  columns: readonly Id[];
  /** Every column of this table in its standard order. */
  offered: readonly Id[];
  labelOf: (id: Id) => string;
  /**
   * Parts of the hidden columns under a title of their own; the rest stands under "Hidden columns".
   * `locked` = protected columns (a lock beside the title); `footnote` then says what showing them means.
   * `max` = at most this many of the group may be shown: `note` says so, and once full its boxes are closed.
   */
  hiddenGroups?: ReadonlyArray<{ key: string; label: string; has: (id: Id) => boolean; locked?: boolean; max?: number; note?: string }>;
  footnote?: string;
  /** `hidden` = the column that has just been taken away. */
  onChange: (next: Id[], hidden: Id | null) => void;
  onReset: () => void;
}) {
  const { t } = useTranslation();
  const ref = useRef<HTMLFieldSetElement>(null);
  const [said, setSaid] = useState('');
  /** What was pressed moves to another place in the page: the focus follows it. */
  const [follow, setFollow] = useState<{ id: Id; part: 'box' | 'earlier' | 'later' } | null>(null);
  useEffect(() => {
    if (!follow) return;
    const place = ref.current?.querySelector(`[data-column="${follow.id}"]`);
    const part = follow.part === 'box' ? null : place?.querySelector<HTMLElement>(`[data-move="${follow.part}"]:not(:disabled)`);
    (part ?? place?.querySelector<HTMLElement>('input'))?.focus();
  }, [follow]);

  const shown = columns.filter((id) => offered.includes(id));
  const hidden = offered.filter((id) => !shown.includes(id));
  const own = hiddenGroups ?? [];
  const groups = [
    { key: 'columns', label: t('columns.hidden'), locked: false, ids: hidden.filter((id) => !own.some(({ has }) => has(id))), note: undefined, full: false },
    ...own.map(({ key, label, has, locked = false, max, note }) => ({
      key,
      label,
      locked,
      ids: hidden.filter(has),
      note,
      full: max !== undefined && shown.filter(has).length >= max,
    })),
  ].filter(({ ids }) => ids.length > 0);

  function set(id: Id, on: boolean) {
    onChange(withColumn(columns, id, on, offered), on ? null : id);
    setSaid(t(on ? 'columns.shownNow' : 'columns.hiddenNow', { name: labelOf(id) }));
    setFollow({ id, part: 'box' });
  }
  function move(id: Id, step: 1 | -1) {
    const next = movedColumn(columns, id, step, offered);
    onChange(next, null);
    setSaid(t('columns.movedTo', { name: labelOf(id), n: next.filter((one) => offered.includes(one)).indexOf(id) + 1, of: shown.length }));
    setFollow({ id, part: step === 1 ? 'later' : 'earlier' });
  }
  const box = (id: Id, on: boolean, closed = false) => (
    <CheckboxField name={`column-${id}`} label={labelOf(id)} checked={on} disabled={closed} onChange={(next) => set(id, next)} />
  );

  return (
    <fieldset ref={ref} className="basis-full rounded-card border border-border bg-card p-4 text-sm">
      <legend className="sr-only">{t('columns.title')}</legend>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-muted-foreground">{t('columns.hint')}</p>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => {
            onReset();
            setSaid(t('columns.isReset'));
          }}
        >
          {t('columns.reset')}
        </Button>
      </div>
      <ol aria-label={t('columns.shown')} className="mt-2 flex flex-wrap gap-2">
        {shown.map((id, index) => (
          <li key={id} data-column={id} className="flex items-center gap-1 rounded-input border border-border ps-3 pe-1">
            {box(id, true)}
            <Button type="button" variant="ghost" size="icon" data-move="earlier" disabled={index === 0} aria-label={t('columns.earlier', { name: labelOf(id) })} onClick={() => move(id, -1)}>
              <ChevronLeftIcon className="rtl:rotate-180" aria-hidden="true" />
            </Button>
            <Button type="button" variant="ghost" size="icon" data-move="later" disabled={index === shown.length - 1} aria-label={t('columns.later', { name: labelOf(id) })} onClick={() => move(id, 1)}>
              <ChevronRightIcon className="rtl:rotate-180" aria-hidden="true" />
            </Button>
          </li>
        ))}
      </ol>
      {groups.map(({ key, label, locked, ids, note, full }) => (
        <fieldset key={key} aria-describedby={note ? `columns-note-${key}` : undefined} className="mt-3">
          <legend className="flex items-center gap-1 font-medium text-muted-foreground">
            {label}
            {locked ? <LockIcon className="size-3.5" aria-hidden="true" /> : null}
          </legend>
          {note ? (
            <p id={`columns-note-${key}`} className={full ? 'text-warning-fg' : 'text-muted-foreground'}>
              {note}
            </p>
          ) : null}
          <div className="flex flex-wrap gap-x-6">
            {ids.map((id) => <div key={id} data-column={id}>{box(id, false, full)}</div>)}
          </div>
        </fieldset>
      ))}
      {footnote ? (
        <p className="mt-3 flex items-center gap-1 text-xs text-muted-foreground">
          <LockIcon className="size-3.5 shrink-0" aria-hidden="true" />
          {footnote}
        </p>
      ) : null}
      <p role="status" className="sr-only">{said}</p>
    </fieldset>
  );
}
