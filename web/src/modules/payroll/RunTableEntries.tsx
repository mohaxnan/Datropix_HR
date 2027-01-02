import { CalculatorIcon, ClockPlusIcon, InfoIcon, PlusIcon } from 'lucide-react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { ApiFailure } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { entryRefusalOf, isOpenRun } from './entryMonth';
import { formatHours, formatSar } from './payrollModel';
import { ENTRY_KINDS, type EntryKind, type PayrollRun } from './payrollTypes';
import type { RunReturn } from './ReturnedRun';
import type { Entered, UncalculatedChanges } from './runEntries';
import { usePayrollTranslation } from './usePayrollTranslation';
import { trialRefusalOf } from './trial/trialModel';

// Adding to a run from its table (T-0197): the buttons of a row, what is not calculated yet, the bar.

/** What can be paid by hand outside the run (T-0280 S3f, S3o). */
export const OUTSIDE_KINDS: readonly EntryKind[] = ['ADDITION', 'OVERTIME'];

/** "+ Deduction" in an employee's row. `compact` = the sign alone, inside a full table: the words are its name and its tooltip. */
export function AddEntryButton({ kind, name, onAdd, compact = false, item }: { kind: EntryKind; name: string; onAdd: (kind: EntryKind) => void; compact?: boolean; /** The one item it adds to, when it stands in its column. */ item?: string }) {
  const { t } = usePayrollTranslation();
  if (compact) {
    const Icon = kind === 'OVERTIME' && !item ? ClockPlusIcon : PlusIcon;
    const what = item ?? t(`row.kind.${kind}`);
    return (
      <Button
        type="button"
        data-add={kind}
        variant="outline"
        size="icon"
        className="size-7 rounded-card border-border text-muted-foreground"
        title={`${t('row.add')} ${what}`}
        onClick={() => onAdd(kind)}
      >
        <Icon className="size-3.5" aria-hidden="true" />
        <span className="sr-only">
          {t('row.add')} {what} ({name})
        </span>
      </Button>
    );
  }
  return (
    <Button type="button" data-add={kind} variant="outline" size="sm" className="gap-1 px-2 text-xs max-md:h-11 max-md:px-3 max-md:text-sm" onClick={() => onAdd(kind)}>
      <PlusIcon aria-hidden="true" />
      <span className="sr-only">{t('row.add')}</span> {t(`row.kind.${kind}`)} <span className="sr-only">({name})</span>
    </Button>
  );
}

/**
 * What was entered in one cell: added or deleted since the calculation, and what is in it already.
 * Each amount that still has entries is a button that opens them. `named` = say the kind (no column around it).
 */
export function EntryMarks({
  changes,
  employeeId,
  name,
  kind,
  onShow,
  editable,
  named = false,
  only,
  outside = false,
}: {
  changes: UncalculatedChanges;
  employeeId: string;
  name: string;
  kind: EntryKind;
  onShow: (kind: EntryKind) => void;
  /** The entries can be changed where the mark leads to. */
  editable: boolean;
  named?: boolean;
  /** In a full table: `calculated` = only what is in the amount already, as a small sign beside it; `changes` = the rest. */
  only?: 'calculated' | 'changes';
  /** `changes` are of what is paid by hand outside the run: said beside each amount. */
  outside?: boolean;
}) {
  const { t } = usePayrollTranslation();
  const cell = changes.of(employeeId, kind);
  const correction = changes.correction(employeeId, kind);
  const was = correction ? <EnteredSum sum={correction.before} sign="" kind={kind} /> : null;
  const marks = [
    { key: 'calculated', sign: '', sum: changes.calculated(employeeId, kind), label: t(changes.corrected(employeeId, kind) ? 'cell.enteredCorrected' : 'cell.entered') },
    { key: 'corrected', sign: '', sum: correction?.after, label: t('row.uncalculated') },
    { key: 'added', sign: '+', sum: cell?.added, label: t('row.uncalculated') },
    { key: 'removed', sign: '-', sum: cell?.removed, label: t('row.uncalculated') },
  ];
  return (
    <>
      {marks.map(({ key, sign, sum, label }) => {
        const isZero = ({ value, days }: Entered) => value === 0 && days === 0;
        // Moved to the other way of paying: nothing is left here of what the calculation had.
        if (!sum || (isZero(sum) && !(key === 'corrected' && correction && !isZero(correction.before)))) return null;
        if (only && (only === 'calculated') !== (key === 'calculated')) return null;
        const small = only === 'calculated';
        // In a full table a row keeps its height: the new amount alone, the rest for a screen reader and the tooltip.
        const short = only === 'changes';
        const quiet = short ? 'sr-only' : undefined;
        // In a column on two lines, so that the first mark does not widen the table under the hand.
        const look = cn(
          'inline-flex border px-2 py-0.5 text-xs whitespace-nowrap',
          key === 'calculated' ? 'border-border text-muted-foreground' : 'border-warning-border bg-warning-bg text-warning-fg',
          short ? 'items-center rounded-badge' : named ? 'flex-wrap items-center gap-x-1.5 rounded-badge' : 'flex-col items-end rounded-input',
        );
        const content = (
          <>
            {named ? <span>{t(`kind.${kind}`)}</span> : null} {outside ? <span>{t('entries.way.outside')}</span> : null}{' '}
            {key === 'corrected' ? (
              <>
                <span className={quiet}>
                  {t('row.was')} {was}
                </span>{' '}
                <span>
                  <span className={quiet}>{t('row.willBe')}</span> <EnteredSum sum={sum} sign="" kind={kind} />
                </span>{' '}
              </>
            ) : (
              <>
                <EnteredSum sum={sum} sign={sign} kind={kind} />{' '}
              </>
            )}
          </>
        );
        // Nothing is left to open behind a deletion.
        if (key === 'removed') {
          return (
            <span key={key} className={look} title={short ? label : undefined}>
              {content}
              <span className={quiet}>{label}</span>
            </span>
          );
        }
        return (
          <button
            key={key}
            type="button"
            title={only ? label : undefined}
            className={
              small
                ? 'inline-flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-badge text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring'
                : cn(look, 'cursor-pointer outline-none hover:border-current focus-visible:ring-2 focus-visible:ring-ring max-md:min-h-11')
            }
            onClick={() => onShow(kind)}
          >
            {small ? <InfoIcon className="size-4" aria-hidden="true" /> : null}
            <span className={small ? 'sr-only' : 'contents'}>
              {content}
              <span className={quiet}>{label}</span>{' '}
              <span className={cn('underline underline-offset-2', quiet)}>{t(editable ? 'cell.openToChange' : 'cell.open')}</span>{' '}
              <span className="sr-only">({name})</span>
            </span>
          </button>
        );
      })}
    </>
  );
}

/** The column is in riyals; hours and work days say what they are. */
function EnteredSum({ sum, sign, kind }: { sum: Entered; sign: string; kind: EntryKind }) {
  const { t } = usePayrollTranslation();
  const parts = [
    sum.value > 0 || sum.days === 0
      ? { text: kind === 'OVERTIME' ? formatHours(sum.value) : formatSar(sum.value), unit: kind === 'OVERTIME' ? t('cell.hours') : null }
      : null,
    sum.days > 0 ? { text: String(sum.days), unit: t('cell.days', { count: sum.days }) } : null,
  ].filter((part) => part !== null);
  return parts.map(({ text, unit }) => (
    <span key={unit ?? 'money'} className="text-sm font-semibold tabular-nums">
      <bdi dir="ltr">{`${sign}${text}`}</bdi> {unit ? <span className="font-normal">{unit}</span> : null}
    </span>
  ));
}

/** Under the employee's name on a phone, where the money columns are off the screen. */
export function PhoneEntries({
  changes,
  outside,
  employeeId,
  name,
  onShow,
  onAdd,
}: {
  changes: UncalculatedChanges;
  /** The same of what is paid by hand outside the run. */
  outside: UncalculatedChanges;
  employeeId: string;
  name: string;
  onShow: (kind: EntryKind) => void;
  onAdd: ((kind: EntryKind) => void) | null;
}) {
  return (
    <div className="mt-2 flex w-72 flex-col items-start gap-2 empty:hidden">
      {ENTRY_KINDS.map((kind) => (
        <EntryMarks key={kind} changes={changes} employeeId={employeeId} name={name} kind={kind} onShow={onShow} editable={onAdd !== null} named />
      ))}
      {OUTSIDE_KINDS.map((kind) => (
        <EntryMarks key={kind} changes={outside} employeeId={employeeId} name={name} kind={kind} onShow={onShow} editable={onAdd !== null} named outside />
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
    changes.edited > 0 ? t('bar.edited', { count: changes.edited }) : null,
    changes.removed > 0 ? t('bar.removed', { count: changes.removed }) : null,
  ].filter(Boolean);
  return (
    <div className={cn('mt-4 bg-background pt-2 pb-3', pinned && 'sticky bottom-0 z-20')}>
      <section
        aria-label={t('bar.label')}
        className="flex min-h-11 flex-wrap items-center justify-between gap-x-3 gap-y-1 rounded-input border border-warning-border bg-warning-bg px-3 py-1.5 text-sm text-warning-fg shadow-md"
      >
        <div role="status" className="min-w-0 flex-1 basis-60">
          <span className="font-semibold">{counts.length > 0 ? `${t('bar.label')}: ${counts.join(' · ')}` : t('bar.changed')}</span>
          {counts.length > 0 ? '. ' : ' '}
          <span>{t(draft ? (mayManage ? 'bar.draft' : 'bar.draftOther') : mayManage ? 'bar.stale' : 'bar.staleOther')}</span>
        </div>
        {mayManage ? (
          <Button type="button" size="sm" className="max-md:h-11" disabled={calculating} onClick={onCalculate}>
            <CalculatorIcon aria-hidden="true" />
            {calculating ? t('run.calculating') : t(draft ? 'run.calculate' : 'run.recalculate')} <span className="sr-only">{t('bar.about')}</span>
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
  // A trial run whose legal entity locked a live run since (T-0244 S9).
  const trial = trialRefusalOf(failure);
  return entryRefusalOf(failure.details) === 'closed' || trial ? (
    <InlineMessage tone="danger" role="alert">
      {trial === 'LIVE_RUN_LOCKED' ? t('trial.err.calcLocked') : trial ? t(`trial.err.${trial}`) : t('err.recalcClosed')}
    </InlineMessage>
  ) : (
    <SaveFailureMessage failure={failure} />
  );
}

/**
 * Why nothing can be changed in this table, and who can open it again. Null while it can be changed.
 * `mayEdit` = the right to change its amounts (T-0244 S3); a manager without it is told that one.
 */
export function ClosedNote({ run, returned, mayManage, mayEdit }: { run: PayrollRun; returned: RunReturn; mayManage: boolean; mayEdit: boolean }) {
  const { t } = usePayrollTranslation();
  if (isOpenRun(run) && mayEdit) return null;
  // He still calculates and sends it: only the amounts are closed to him.
  if (isOpenRun(run) && mayManage) {
    return (
      <InlineMessage tone="info" role="status" className="mb-4">
        {t('amountsRight.noRight')}
      </InlineMessage>
    );
  }
  const sentBack = returned.kind === 'returned' || returned.kind === 'rejected';
  const reason = isOpenRun(run) ? 'noRight' : run.status === 'REVIEWED' && sentBack ? 'sentBack' : run.status;
  return (
    <InlineMessage tone="info" role="status" className="mb-4">
      <p className="font-semibold">{t('closed.title')}</p>
      <p>{t(`closed.${reason}`)}</p>
    </InlineMessage>
  );
}
