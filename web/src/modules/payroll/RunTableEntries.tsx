import { CalculatorIcon, PlusIcon } from 'lucide-react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { entryRefusalOf, isOpenRun } from './entryMonth';
import { formatHours, formatSar } from './payrollModel';
import { ENTRY_KINDS, type EntryKind, type PayrollRun } from './payrollTypes';
import type { RunReturn } from './ReturnedRun';
import type { UncalculatedChanges } from './runEntries';
import { usePayrollTranslation } from './usePayrollTranslation';

// Adding to a run from its table (T-0197): the buttons of a row, what is not calculated yet, the bar.

/** "+ Deduction" in an employee's row. */
export function AddEntryButton({ kind, name, onAdd }: { kind: EntryKind; name: string; onAdd: (kind: EntryKind) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <Button type="button" variant="outline" size="sm" className="gap-1 px-2 text-xs max-md:h-11 max-md:px-3 max-md:text-sm" onClick={() => onAdd(kind)}>
      <PlusIcon aria-hidden="true" />
      <span className="sr-only">{t('row.add')}</span> {t(`row.kind.${kind}`)} <span className="sr-only">({name})</span>
    </Button>
  );
}

/** What was added or deleted in one cell since the calculation. `named` = say the kind (no column around it). */
export function UncalculatedMarks({
  changes,
  employeeId,
  kind,
  named = false,
}: {
  changes: UncalculatedChanges;
  employeeId: string;
  kind: EntryKind;
  named?: boolean;
}) {
  const { t } = usePayrollTranslation();
  const cell = changes.of(employeeId, kind);
  if (!cell) return null;
  const value = (amount: number) => (kind === 'OVERTIME' ? formatHours(amount) : formatSar(amount));
  return (
    <>
      {[
        { key: 'added', sign: '+', amount: cell.added },
        { key: 'removed', sign: '-', amount: cell.removed },
      ].map(({ key, sign, amount }) =>
        amount > 0 ? (
          // In a column on two lines, so that the first mark does not widen the table under the hand.
          <span
            key={key}
            className={cn(
              'inline-flex border border-warning-border bg-warning-bg px-2 py-0.5 text-xs whitespace-nowrap text-warning-fg',
              named ? 'items-center gap-1.5 rounded-badge' : 'flex-col items-end rounded-input',
            )}
          >
            {named ? <span>{t(`kind.${kind}`)} </span> : null}
            <bdi dir="ltr" className="text-sm font-semibold tabular-nums">{`${sign}${value(amount)}`}</bdi>{' '}
            <span>{t('row.uncalculated')}</span>
          </span>
        ) : null,
      )}
    </>
  );
}

/** Under the employee's name on a phone, where the money columns are off the screen. */
export function PhoneEntries({
  changes,
  employeeId,
  name,
  onAdd,
}: {
  changes: UncalculatedChanges;
  employeeId: string;
  name: string;
  onAdd: ((kind: EntryKind) => void) | null;
}) {
  return (
    <div className="mt-2 flex w-72 flex-col items-start gap-2 empty:hidden">
      {ENTRY_KINDS.map((kind) => (
        <UncalculatedMarks key={kind} changes={changes} employeeId={employeeId} kind={kind} named />
      ))}
      {onAdd ? (
        <div className="flex flex-wrap gap-2">
          {ENTRY_KINDS.map((kind) => (
            <AddEntryButton key={kind} kind={kind} name={name} onAdd={onAdd} />
          ))}
        </div>
      ) : null}
    </div>
  );
}

/**
 * The one place that says what is not in the numbers yet and calculates it. It stays at the bottom of
 * the window while the table scrolls behind it.
 */
export function UncalculatedBar({
  run,
  changes,
  mayManage,
  calculating,
  failure,
  pinned,
  onCalculate,
}: {
  run: PayrollRun;
  changes: UncalculatedChanges;
  mayManage: boolean;
  calculating: boolean;
  failure: ApiFailure | null;
  /** At the bottom of the window; otherwise under the table only. */
  pinned: boolean;
  onCalculate: () => void;
}) {
  const { t } = usePayrollTranslation();
  const draft = run.status === 'DRAFT';
  const counts = [
    changes.added > 0 ? t('bar.added', { count: changes.added }) : null,
    changes.removed > 0 ? t('bar.removed', { count: changes.removed }) : null,
  ].filter(Boolean);
  return (
    <div className={cn('mt-4 bg-background pt-2 pb-3', pinned && 'sticky bottom-0 z-20')}>
      <section
        aria-label={t('bar.label')}
        className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-warning-border bg-warning-bg px-4 py-3 text-sm text-warning-fg shadow-md"
      >
        <div role="status" className="min-w-0 flex-1 basis-60">
          <p className="font-semibold">{counts.length > 0 ? `${t('bar.label')}: ${counts.join(' · ')}` : t('bar.changed')}</p>
          <p>{t(draft ? 'bar.draft' : 'bar.stale')}</p>
        </div>
        {mayManage ? (
          <Button type="button" className="max-sm:h-11 max-sm:w-full" disabled={calculating} onClick={onCalculate}>
            <CalculatorIcon aria-hidden="true" />
            {calculating ? t('run.calculating') : t(draft ? 'run.calculate' : 'run.recalculate')}
          </Button>
        ) : null}
      </section>
      <CalculateFailure failure={failure} />
    </div>
  );
}

/** Why the run was not calculated. */
export function CalculateFailure({ failure }: { failure: ApiFailure | null }) {
  const { t } = usePayrollTranslation();
  if (!failure) return null;
  return entryRefusalOf(failure.details) === 'closed' ? (
    <InlineMessage tone="danger" role="alert">
      {t('err.recalcClosed')}
    </InlineMessage>
  ) : (
    <SaveFailureMessage failure={failure} />
  );
}

/** Why nothing can be changed in this table, and who can open it again. Null while it can be changed. */
export function ClosedNote({ run, returned, mayManage }: { run: PayrollRun; returned: RunReturn; mayManage: boolean }) {
  const { t } = usePayrollTranslation();
  if (isOpenRun(run) && mayManage) return null;
  const sentBack = returned.kind === 'returned' || returned.kind === 'rejected';
  const reason = isOpenRun(run) ? 'noRight' : run.status === 'REVIEWED' && sentBack ? 'sentBack' : run.status;
  return (
    <InlineMessage tone="info" role="status" className="mb-4">
      <p className="font-semibold">{t('closed.title')}</p>
      <p>{t(`closed.${reason}`)}</p>
    </InlineMessage>
  );
}
