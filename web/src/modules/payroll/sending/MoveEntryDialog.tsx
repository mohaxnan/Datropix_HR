import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { hasFiles } from '../EntryFiles';
import { useRunRights } from '../groupRights';
import { payGroupsApi } from '../payGroups/payGroupsApi';
import { unrunMonthRefusal } from '../payGroups/payGroupsModel';
import { useGroupName } from '../payGroups/PayGroupUi';
import { entryRefusalOf, newEntryKey } from '../entryMonth';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import { PRIOR_OVERPAYMENT, entryServerErrors, formatSar, sarInputValue } from '../payrollModel';
import type { PayrollRun, RunEntry, StopEntry } from '../payrollTypes';
import { RiyalText } from '../RiyalText';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { FinishPanel, type Pending, finishLabel, seenOf, useFinishMove } from './HalfMoves';
import { cameFrom, couldStay, laterMonths, partOf, restOf, unfinishedSource } from './sendingModel';

/**
 * A part of a typed deduction stays in this month, or nothing, and the rest is entered in a later one. Two steps: the
 * later month first, so that nothing is lost when the second one fails. The same dialog then finishes it; a note line
 * on each half lets the run page find one left half-way after the dialog is gone (q546-1).
 */
export function MoveEntryDialog({
  run,
  entry,
  stop,
  overBy,
  label,
  onClose,
  onEdited,
  onDeleted,
  onDone,
  onStale,
  onUndone,
}: {
  run: PayrollRun;
  /** As the list behind has it now: after "changed meanwhile" it is the new one. */
  entry: RunEntry;
  stop: StopEntry;
  overBy: number;
  label: string;
  /** `half`: the rest is in the later month and the entry here was not changed. */
  onClose: (half: boolean) => void;
  onEdited: (before: RunEntry, after: RunEntry) => void;
  onDeleted: (entry: RunEntry) => void;
  onDone: (message: string) => void;
  onStale: () => void;
  onUndone?: (later: RunEntry) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const groupName = useGroupName();
  const mayCreate = useRunRights(run)('PREPARE');
  const inDays = !!entry.days;
  const proposal = couldStay(stop, overBy);
  const [part, setPart] = useState(stop.can_split && proposal > 0);
  const [stays, setStays] = useState(proposal > 0 ? (inDays ? String(proposal) : sarInputValue(proposal)) : '');
  const runs = useApiLoad(() => payrollApi.listRuns(client, { legal_entity_id: run.legal_entity_id, limit: PAYROLL_MAX_PAGE }), [client, run.legal_entity_id]);
  const later = runs.state.status === 'ready' ? laterMonths(run, runs.state.data.items) : null;
  const [chosen, setChosen] = useState('');
  const target = later?.open.find((one) => one.id === chosen) ?? later?.open[0] ?? null;
  const [key] = useState(newEntryKey);
  const [error, setError] = useState<string | undefined>();
  const [refused, setRefused] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [creating, setCreating] = useState(false);
  /** The failure is that of the new run, not of the amount. */
  const [notCreated, setNotCreated] = useState(false);
  const [half, setHalf] = useState<Pending | null>(null);
  const finishing = useFinishMove({ run, entry, pending: half, label, onEdited, onDeleted, onDone, onStale, onUndone });

  const typed = part ? partOf(entry, stays) : { stays: 0 };
  const say = (value: number) => (inDays ? t('payslip.days', { count: value }) : `${formatSar(value)} ${t('common.sar')}`);
  const whole = entry.days ?? entry.amount ?? 0;

  async function create(month: string) {
    setCreating(true);
    setRefused(null);
    setNotCreated(false);
    setFailure(null);
    const outcome = await callApi(() =>
      // By the group of this run: a role in a group may do that, and the company's own route makes the run of the main group (q988-1).
      run.pay_group_id ? payGroupsApi.createRun(client, run.pay_group_id, { month }) : payrollApi.createRun(client, { legal_entity_id: run.legal_entity_id, month }),
    );
    setCreating(false);
    if (outcome.ok && runs.state.status === 'ready') {
      runs.setData({ ...runs.state.data, items: [outcome.data, ...runs.state.data.items] });
      setChosen(outcome.data.id);
    } else if (outcome.ok || outcome.failure.details.some(({ code }) => code === 'DUPLICATE')) runs.reload();
    else {
      const unrun = unrunMonthRefusal(outcome.failure);
      if (unrun) {
        setRefused(unrun.month ? t('move.unrun', { month: monthLabel(unrun.month) }) : t('move.unrunNoMonth'));
        return;
      }
      setNotCreated(true);
      setFailure(outcome.failure);
    }
  }

  /**
   * q552-1: this entry is the rest of a split or move whose entry in an earlier month still holds the whole amount.
   * Read now from the earlier runs (only for an entry that is a rest); a failed read refuses too.
   */
  async function unfinishedSourceNow(): Promise<{ run: PayrollRun } | { failure: ApiFailure } | null> {
    if (!cameFrom(entry) || runs.state.status !== 'ready') return null;
    const earlier = runs.state.data.items.filter((one) => one.legal_entity_id === run.legal_entity_id && one.month < run.month);
    const lists = await Promise.all(earlier.map((one) => callApi(() => payrollApi.listEntries(client, one.id))));
    const failed = lists.find((one) => !one.ok);
    if (failed && !failed.ok) return { failure: failed.failure };
    return unfinishedSource(entry, earlier.map((one, index) => ({ run: one, entries: lists[index]!.ok ? lists[index]!.data.items : [] })));
  }

  async function submit() {
    setNotCreated(false);
    setFailure(null);
    setRefused(null);
    if (half) {
      await finishing.submit();
      return false;
    }
    setError('error' in typed ? typed.error : undefined);
    if ('error' in typed) return true;
    if (!target) {
      setRefused(t('add.needMonth'));
      return false;
    }
    setSaving(true);
    const source = await unfinishedSourceNow();
    if (source !== null) {
      setSaving(false);
      if ('failure' in source) setFailure(source.failure);
      else setRefused(t('move.sourceHalfWay', { month: monthLabel(source.run.month) }));
      return false;
    }
    const body = { ...restOf(entry, typed.stays, t('move.noteFrom', { month: monthLabel(run.month) })), idempotency_key: key, reason: t('move.noteFrom', { month: monthLabel(run.month) }) };
    const outcome = await callApi(() => payrollApi.addEntry(client, target.id, body));
    if (!outcome.ok) {
      setSaving(false);
      const refusal = entryRefusalOf(outcome.failure.details);
      const named = Object.values(entryServerErrors(outcome.failure.details))[0];
      if (refusal) setRefused(t(refusal === 'closed' ? 'err.closedRun' : refusal === 'trial' ? 'trial.noEntries' : 'err.notInRun', { month: monthLabel(target.month) }));
      else if (named) setRefused(t(named));
      else setFailure(outcome.failure);
      if (refusal === 'closed') runs.reload();
      return false;
    }
    setSaving(false);
    // The second step at once, with the numbers HR pressed on; if it fails, the dialog stays half-way.
    const started: Pending = { later: outcome.data, laterRun: target, seen: seenOf(entry) };
    setHalf(started);
    await finishing.submit(started);
    return false;
  }

  return (
    <FormDialog
      title={t('move.title', { name: label })}
      description={half ? undefined : <RiyalText>{t('move.lead', { amount: say(whole), month: monthLabel(run.month) })}</RiyalText>}
      saving={saving || finishing.saving}
      failure={half ? finishing.failure : failure}
      denied={t(notCreated ? 'move.createDenied' : 'amountsRight.denied')}
      hasErrors={!!error}
      onClose={() => onClose(half !== null)}
      onSubmit={submit}
      submitLabel={half ? finishLabel(finishing, t) : t(part ? 'move.savePart' : 'move.saveAll')}
      hideSubmit={half ? !finishing.finished && !finishing.plan && !finishing.canUndo : !target}
    >
      {half ? (
        <FinishPanel entry={entry} pending={half} finish={finishing} />
      ) : (
        <>
          {stop.can_split ? (
            <fieldset className="flex flex-col gap-1">
              <legend className="mb-1 text-sm font-medium">{t('move.how')}</legend>
              {[true, false].map((one) => (
                <label key={String(one)} className="flex min-h-(--control-height) items-center gap-2 text-sm">
                  <input type="radio" name="move-how" className="size-4 accent-primary" checked={part === one} onChange={() => setPart(one)} />
                  {t(one ? 'move.part' : 'move.all')}
                </label>
              ))}
            </fieldset>
          ) : null}
          {part ? (
            <Field label={t(inDays ? 'move.staysDays' : 'move.stays')} hint={t('move.staysHint')} required error={error ? t(error) : undefined}>
              {(control) => (
                <Input
                  {...control}
                  inputMode={inDays ? 'numeric' : 'decimal'}
                  dir="ltr"
                  value={stays}
                  onChange={({ target: { value } }) => {
                    setStays(value);
                    setError(undefined);
                  }}
                />
              )}
            </Field>
          ) : null}
          {runs.state.status === 'loading' ? <LoadingState lines={1} /> : null}
          {runs.state.status === 'failed' ? <ApiFailureState failure={runs.state.failure} onRetry={runs.reload} headingLevel={3} /> : null}
          {later && target ? (
            <Field label={t('move.month')} required>
              {(control) => (
                <Select {...control} value={target.id} onChange={(event) => setChosen(event.target.value)}>
                  {later.open.map((one) => (
                    <option key={one.id} value={one.id}>
                      {monthLabel(one.month)}
                      {one.pay_group && one.pay_group_id !== run.pay_group_id ? ` — ${groupName(one.pay_group)}` : null}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : null}
          {later && !later.own ? (
            <InlineMessage tone="info">
              <p>{t(target ? 'move.noOwnMonth' : 'move.noMonth')}</p>
              {mayCreate ? (
                <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" disabled={creating} onClick={() => void create(later.next)}>
                  {creating ? t('open.creating') : t('open.create', { month: monthLabel(later.next) })}
                </Button>
              ) : (
                <p>{t('move.askForMonth')}</p>
              )}
            </InlineMessage>
          ) : null}
          {refused ? (
            <InlineMessage tone="danger" role="alert">
              {refused}
            </InlineMessage>
          ) : null}
          {target && 'stays' in typed ? (
            <InlineMessage tone="info">
              <ul className="flex list-disc flex-col gap-1 ps-5">
                <li>
                  <RiyalText>{part ? t('move.effect.stays', { amount: say(typed.stays), month: monthLabel(run.month) }) : t('move.effect.nothing', { month: monthLabel(run.month) })}</RiyalText>
                </li>
                <li>
                  <RiyalText>{t('move.effect.rest', { amount: say(whole - typed.stays), month: monthLabel(target.month) })}</RiyalText>
                </li>
                {hasFiles(entry) ? <li>{t(part ? 'move.effect.filesPart' : 'move.effect.filesAll')}</li> : null}
                {entry.code === PRIOR_OVERPAYMENT ? <li>{t('move.effect.consent')}</li> : null}
              </ul>
            </InlineMessage>
          ) : null}
        </>
      )}
    </FormDialog>
  );
}
