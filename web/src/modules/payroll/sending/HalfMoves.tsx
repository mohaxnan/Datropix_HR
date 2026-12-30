import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isOpenRun } from '../entryMonth';
import { PAYROLL_MAX_PAGE, callDelete, payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import type { PayrollRun, RunEntry } from '../payrollTypes';
import { useLineLabel } from '../payrollUi';
import { LineButton, RunLine } from '../run/RunLine';
import { RiyalText, typed } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type HalfMove, finishPlan, halfMoves, loweredNote, pointsTo, wholeOf } from './sendingModel';
import { useRunDirectory } from '../run/runDirectory';

// A split or move whose rest is in a later month while the entry here was not lowered (q546-1), and finishing it only
// with the numbers as they are now (q546-2). Found from the notes the server returns; nothing new is asked of it.

/** The rest in the later month, and the entry here as HR last saw it. */
export interface Pending {
  later: RunEntry;
  laterRun: Pick<PayrollRun, 'id' | 'month' | 'status'>;
  seen: { version: number; whole: number };
}

export const seenOf = (entry: RunEntry): Pending['seen'] => ({ version: entry.version ?? 0, whole: wholeOf(entry) });

type Choice = 'finish' | 'undo';

/**
 * Finishes a split or move, or takes its rest back from the later month. Nothing is sent with numbers HR has not seen:
 * when the entry here changed since (a list read again after "changed meanwhile"), the new amount is shown first.
 * `pending` null = nothing is half-way yet (the split dialog before its first step).
 */
export function useFinishMove({
  run,
  entry,
  pending,
  label,
  onEdited,
  onDeleted,
  onDone,
  onStale,
  onUndone,
}: {
  run: PayrollRun;
  entry: RunEntry;
  pending: Pending | null;
  label: string;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  onDeleted: (entry: RunEntry) => void;
  onDone: (message: string) => void;
  onStale: () => void;
  onUndone?: (later: RunEntry) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const [taken, setSeen] = useState<Pending['seen'] | null>(null);
  const [choice, setChoice] = useState<Choice>('finish');
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [stale, setStale] = useState(false);
  const [saving, setSaving] = useState(false);
  const now = seenOf(entry);
  const changedSince = (seen: Pending['seen']) => now.version !== seen.version || now.whole !== seen.whole;
  const seen = taken ?? pending?.seen ?? now;
  // Lowered already, also when only the answer was lost: the entry here names the later one.
  const finished = pending !== null && pointsTo(entry, pending.later);
  const changed = pending !== null && !finished && changedSince(seen);
  const plan = pending ? finishPlan(entry, pending.later) : null;
  const canUndo = pending ? isOpenRun(pending.laterRun) : false;
  const chosen: Choice = plan ? choice : 'undo';

  /** `start` = the first step was just saved: finish at once with the numbers HR pressed on. */
  async function submit(start?: Pending): Promise<void> {
    const half = start ?? pending;
    if (!half) return;
    setFailure(null);
    if (!start && finished) return onDone(t('move.donePart', { name: label, month: monthLabel(half.laterRun.month) }));
    const sawLast = start ? start.seen : seen;
    if (changedSince(sawLast)) {
      // q546-2: the entry here changed since HR last chose. Nothing is sent; this press only takes the new amount in,
      // and the next one finishes with it.
      setSeen(now);
      setStale(false);
      return;
    }
    const month = monthLabel(half.laterRun.month);
    const steps = finishPlan(entry, half.later);
    setSaving(true);
    if ((start ? 'finish' : chosen) === 'undo') {
      // The rest as it was read: one changed since in its month is refused (STALE_VERSION) and stays.
      const outcome = await callDelete(() => payrollApi.deleteEntry(client, half.laterRun.id, half.later.id, half.later.version ?? 0, t('move.reasonUndo', { month: monthLabel(run.month) })));
      setSaving(false);
      if (outcome.ok || outcome.failure.code === 'NOT_FOUND') {
        onUndone?.(half.later);
        return onDone(t('move.undone', { name: label, month }));
      }
      onStale();
      return setFailure(outcome.failure);
    }
    if (!steps) return setSaving(false);
    const done = () => onDone(t(steps.stays === null ? 'move.doneAll' : 'move.donePart', { name: label, month }));
    if (steps.stays === null) {
      // q552-2: only the entry HR saw is deleted, as a lowering sends the version it saw.
      const outcome = await callDelete(() => payrollApi.deleteEntry(client, run.id, entry.id, sawLast.version, t('move.noteTo', { month })));
      setSaving(false);
      if (outcome.ok || outcome.failure.code === 'NOT_FOUND') {
        onDeleted(entry);
        return done();
      }
      if (outcome.failure.details.some(({ code }) => code === 'STALE_VERSION')) {
        setStale(true);
        onStale();
        return;
      }
      onStale();
      return setFailure(outcome.failure);
    }
    const change = entry.days ? { days: steps.stays } : { amount: steps.stays };
    const note = loweredNote(entry, t('move.noteTo', { month }), half.later);
    const outcome = await callApi(() => payrollApi.updateEntry(client, run.id, entry.id, { ...change, note, expected_version: sawLast.version, reason: t('move.noteTo', { month }) }));
    setSaving(false);
    if (outcome.ok) {
      onEdited(entry, { ...outcome.data, file_count: outcome.data.file_count ?? entry.file_count });
      return done();
    }
    if (outcome.failure.details.some(({ code }) => code === 'STALE_VERSION')) {
      // The list is read again; its new amount then shows here.
      setStale(true);
      onStale();
      return;
    }
    setFailure(outcome.failure);
    // Saved, with only the answer lost? The list read again tells.
    onStale();
  }

  return { finished, changed, stale, plan, canUndo, chosen, setChoice, failure, saving, submit };
}

/** What is where now, and the two ways out of it. */
export function FinishPanel({ entry, pending, finish }: { entry: RunEntry; pending: Pending; finish: ReturnType<typeof useFinishMove> }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const say = (value: number) => (entry.days ? t('payslip.days', { count: value }) : `${formatSar(value)} ${t('common.sar')}`);
  const month = monthLabel(pending.laterRun.month);
  const { plan, changed, stale, canUndo, chosen } = finish;
  const sayLater = pending.later.days ? t('payslip.days', { count: pending.later.days }) : `${formatSar(pending.later.amount ?? 0)} ${t('common.sar')}`;
  if (finish.finished) {
    return (
      <InlineMessage tone="success" role="status">
        <RiyalText>{t('move.alreadyDone', { month, amount: say(wholeOf(entry)) })}</RiyalText>
      </InlineMessage>
    );
  }
  return (
    <>
      {changed || stale ? (
        <InlineMessage tone="warning" role="alert">
          <RiyalText>{changed ? t('move.changed', { amount: say(wholeOf(entry)) }) : t('move.changedReading')}</RiyalText>
        </InlineMessage>
      ) : null}
      <InlineMessage tone="danger" role="alert">
        <p className="font-semibold">{t('move.halfTitle')}</p>
        {plan ? (
          <p>
            <RiyalText>{t(plan.stays === null ? 'move.halfAll' : 'move.halfPart', { month, amount: say(plan.stays ?? 0) })}</RiyalText>
          </p>
        ) : (
          <p>
            <RiyalText>{t('move.cannotFinish', { amount: say(wholeOf(entry)), month, rest: sayLater })}</RiyalText>
          </p>
        )}
      </InlineMessage>
      {canUndo ? (
        <fieldset className="flex flex-col gap-1">
          <legend className="mb-1 text-sm font-medium">{t('move.choose')}</legend>
          {plan ? (
            <ChoiceRow checked={chosen === 'finish'} onChange={() => finish.setChoice('finish')}>
              {plan.stays === null ? t('move.choiceFinishAll') : t('move.choiceFinishPart', { amount: say(plan.stays) })}
            </ChoiceRow>
          ) : null}
          <ChoiceRow checked={chosen === 'undo'} onChange={() => finish.setChoice('undo')}>
            {t('move.choiceUndo', { month, rest: sayLater })}
          </ChoiceRow>
        </fieldset>
      ) : null}
    </>
  );
}

function ChoiceRow({ checked, onChange, children }: { checked: boolean; onChange: () => void; children: string }) {
  return (
    <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
      <input type="radio" name="move-finish" className="size-4 shrink-0 accent-primary" checked={checked} onChange={onChange} />
      <span>
        <RiyalText>{children}</RiyalText>
      </span>
    </label>
  );
}

/** The submit button says what it does. */
export function finishLabel(finish: ReturnType<typeof useFinishMove>, t: ReturnType<typeof usePayrollTranslation>['t']): string {
  if (finish.changed) return t('move.seen');
  return finish.chosen === 'undo' ? t('move.undo') : t('move.finish');
}

// --- found again when the page is opened -------------------------------------------------------------

export interface LoadedHalves {
  found: HalfMove[];
  /** The later months could not be read: whether something was left half-way is not known. */
  failed: boolean;
  check: () => void;
  /** The rest was deleted from its month. */
  forget: (later: RunEntry) => void;
}

/**
 * Reads the entries of every later run of the company (usually none or one) while this run can be changed and has a
 * typed deduction. Asked again by {@link LoadedHalves.check}, e.g. after a split dialog was closed.
 */
export function useHalfMoves(run: PayrollRun, items: readonly RunEntry[], enabled: boolean): LoadedHalves {
  const client = useApiClient();
  const [later, setLater] = useState<{ run: PayrollRun; entries: readonly RunEntry[] }[]>([]);
  const [failed, setFailed] = useState(false);
  const [turn, setTurn] = useState(0);
  const active = enabled && items.some((one) => one.kind === 'DEDUCTION');
  const { legal_entity_id: entity, month } = run;
  useEffect(() => {
    let live = true;
    if (!active) {
      setLater([]);
      setFailed(false);
      return;
    }
    void (async () => {
      const runs = await callApi(() => payrollApi.listRuns(client, { legal_entity_id: entity, limit: PAYROLL_MAX_PAGE }));
      const after = runs.ok ? runs.data.items.filter((one) => one.legal_entity_id === entity && one.month > month) : [];
      const lists = await Promise.all(after.map((one) => callApi(() => payrollApi.listEntries(client, one.id))));
      if (!live) return;
      setFailed(!runs.ok || lists.some((one) => !one.ok));
      setLater(after.flatMap((one, index) => {
        const list = lists[index]!;
        return list.ok ? [{ run: one, entries: list.data.items }] : [];
      }));
    })();
    return () => {
      live = false;
    };
  }, [client, entity, month, active, turn]);
  const found = useMemo(() => halfMoves(items, later), [items, later]);
  const check = useCallback(() => setTurn((value) => value + 1), []);
  const forget = useCallback(
    (gone: RunEntry) => setLater((prev) => prev.map((one) => ({ ...one, entries: one.entries.filter((entry) => entry.id !== gone.id) }))),
    [],
  );
  return { found, failed, check, forget };
}

/** On the page: that something was left half-way, and the way to finish it. */
export function HalfMovesLine({ halves, onOpen }: { halves: LoadedHalves; onOpen: () => void }) {
  const { t } = usePayrollTranslation();
  if (halves.found.length > 0) {
    return (
      <RunLine
        tone="danger"
        actions={
          <LineButton dialog onClick={onOpen}>
            {t('move.block.open')}
          </LineButton>
        }
      >
        <span className="font-semibold">{t('move.block.title')}</span>
        {t('common.comma')}
        {t('runPage.line.halves')}
      </RunLine>
    );
  }
  if (!halves.failed) return null;
  return (
    <RunLine tone="warning" actions={<LineButton onClick={halves.check}>{t('approval.retry')}</LineButton>}>
      {t('move.block.failed')}
    </RunLine>
  );
}

/** In its panel: each entry whose amount would be deducted twice, and the way to repair it. */
export function HalfMoves({
  halves,
  run,
  onEdited,
  onDeleted,
  onStale,
}: {
  halves: LoadedHalves;
  run: PayrollRun;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  onDeleted: (entry: RunEntry) => void;
  onStale: () => void;
}) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState<string | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const shown = halves.found.find(({ later }) => later.id === open);
  return (
    <div className="flex flex-col gap-3">
      {halves.found.length === 0 && !said ? <p className="text-sm">{t('runPage.line.noHalves')}</p> : null}
      {said ? (
        <InlineMessage tone="success" role="status">
          {said}
        </InlineMessage>
      ) : null}
      {halves.found.length > 0 ? <Found halves={halves} onOpen={(id) => { setSaid(null); setOpen(id); }} /> : null}
      {shown ? (
        <ResumeMoveDialog
          run={run}
          half={shown}
          onClose={() => setOpen(null)}
          onEdited={onEdited}
          onDeleted={onDeleted}
          onStale={onStale}
          onUndone={halves.forget}
          onDone={(text) => {
            setOpen(null);
            setSaid(text);
            halves.check();
          }}
        />
      ) : null}
    </div>
  );
}

function Found({ halves, onOpen }: { halves: LoadedHalves; onOpen: (laterId: string) => void }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const lineLabel = useLineLabel();
  const pick = usePick();
  const directory = useRunDirectory();
  const nameOf = (id: string) => {
    const found = directory.byId.get(id);
    return found ? pick(found.full_name_ar, found.full_name_en) : t('common.unknownEmployee');
  };
  const say = (one: RunEntry) => (one.days ? t('payslip.days', { count: one.days }) : `${formatSar(one.amount ?? 0)} ${t('common.sar')}`);
  return (
    <InlineMessage tone="danger">
      <ul className="flex flex-col gap-3">
        {halves.found.map(({ entry, later, laterRun }) => (
          <li key={later.id} className="flex flex-col gap-2">
            <p className="wrap-anywhere">
              <RiyalText>{t('move.block.item', { name: typed(lineLabel(entry)), person: typed(nameOf(entry.employee_id)), rest: say(later), month: monthLabel(laterRun.month), amount: say(entry) })}</RiyalText>
            </p>
            <div>
              <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => onOpen(later.id)}>
                {t('move.block.open')} <span className="sr-only">({`${lineLabel(entry)}, ${nameOf(entry.employee_id)}`})</span>
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </InlineMessage>
  );
}

function ResumeMoveDialog({
  run,
  half: { entry, later, laterRun },
  onClose,
  onEdited,
  onDeleted,
  onStale,
  onUndone,
  onDone,
}: {
  run: PayrollRun;
  half: HalfMove;
  onClose: () => void;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  onDeleted: (entry: RunEntry) => void;
  onStale: () => void;
  onUndone: (later: RunEntry) => void;
  onDone: (message: string) => void;
}) {
  const { t } = usePayrollTranslation();
  const lineLabel = useLineLabel();
  const label = lineLabel(entry);
  const [pending] = useState<Pending>(() => ({ later, laterRun, seen: seenOf(entry) }));
  const finish = useFinishMove({ run, entry, pending: { ...pending, later }, label, onEdited, onDeleted, onDone, onStale, onUndone });
  return (
    <FormDialog
      title={t('move.title', { name: label })}
      saving={finish.saving}
      failure={finish.failure}
      denied={t('amountsRight.denied')}
      hasErrors={false}
      onClose={onClose}
      onSubmit={async () => {
        await finish.submit();
        return false;
      }}
      submitLabel={finishLabel(finish, t)}
      hideSubmit={!finish.plan && !finish.canUndo}
    >
      <FinishPanel entry={entry} pending={{ ...pending, later }} finish={finish} />
    </FormDialog>
  );
}
