import { useState } from 'react';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { hasFiles } from '../EntryFiles';
import { entryRefusalOf, newEntryKey } from '../entryMonth';
import { PAYROLL_MAX_PAGE, callDelete, payrollApi } from '../payrollApi';
import { PRIOR_OVERPAYMENT, entryServerErrors, formatSar, sarInputValue } from '../payrollModel';
import type { PayrollRun, RunEntry, StopEntry } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { couldStay, laterMonths, partOf, restOf } from './sendingModel';

/** The rest is in the later month; here the entry is still whole. Nothing of it is sent twice by pressing again. */
interface Half {
  month: string;
  /** What stays here; null = nothing does. */
  stays: number | null;
}

/**
 * A part of a typed deduction stays in this month, or nothing, and the rest is entered in a later one. Two steps: the
 * later month first, so that nothing is lost when the second one fails. The same dialog then finishes it.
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
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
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
  const [half, setHalf] = useState<Half | null>(null);

  const typed = part ? partOf(entry, stays) : { stays: 0 };
  const say = (value: number) => (inDays ? t('payslip.days', { count: value }) : `${formatSar(value)} ${t('common.sar')}`);
  const whole = entry.days ?? entry.amount ?? 0;

  async function create(month: string) {
    setCreating(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.createRun(client, { legal_entity_id: run.legal_entity_id, month }));
    setCreating(false);
    if (outcome.ok && runs.state.status === 'ready') {
      runs.setData({ ...runs.state.data, items: [outcome.data, ...runs.state.data.items] });
      setChosen(outcome.data.id);
    } else if (outcome.ok || outcome.failure.details.some(({ code }) => code === 'DUPLICATE')) runs.reload();
    else setFailure(outcome.failure);
  }

  /** The second step: what is in the later month must not stay here too. */
  async function finish({ month, stays: left }: Half) {
    const done = () => onDone(t(left === null ? 'move.doneAll' : 'move.donePart', { name: label, month: monthLabel(month) }));
    if (left === null) {
      const outcome = await callDelete(() => payrollApi.deleteEntry(client, run.id, entry.id));
      if (outcome.ok || outcome.failure.code === 'NOT_FOUND') {
        onDeleted(entry);
        return done();
      }
      setFailure(outcome.failure);
    } else {
      const change = inDays ? { days: left } : { amount: left };
      const outcome = await callApi(() => payrollApi.updateEntry(client, run.id, entry.id, { ...change, expected_version: entry.version ?? 0 }));
      if (outcome.ok) {
        onEdited(entry, { ...outcome.data, file_count: outcome.data.file_count ?? entry.file_count });
        return done();
      }
      setFailure(outcome.failure);
    }
    onStale();
    setHalf({ month, stays: left });
    setSaving(false);
  }

  async function submit() {
    setFailure(null);
    setRefused(null);
    if (half) {
      setSaving(true);
      await finish(half);
      return false;
    }
    setError('error' in typed ? typed.error : undefined);
    if ('error' in typed) return true;
    if (!target) return false;
    setSaving(true);
    const body = { ...restOf(entry, typed.stays), idempotency_key: key };
    const outcome = await callApi(() => payrollApi.addEntry(client, target.id, body));
    if (!outcome.ok) {
      setSaving(false);
      const refusal = entryRefusalOf(outcome.failure.details);
      const named = Object.values(entryServerErrors(outcome.failure.details))[0];
      if (refusal) setRefused(t(refusal === 'closed' ? 'err.closedRun' : 'err.notInRun', { month: monthLabel(target.month) }));
      else if (named) setRefused(t(named));
      else setFailure(outcome.failure);
      if (refusal === 'closed') runs.reload();
      return false;
    }
    await finish({ month: target.month, stays: part ? typed.stays : null });
    return false;
  }

  return (
    <FormDialog
      title={t('move.title', { name: label })}
      description={half ? undefined : t('move.lead', { amount: say(whole), month: monthLabel(run.month) })}
      saving={saving}
      failure={half ? null : failure}
      hasErrors={!!error}
      onClose={() => onClose(half !== null)}
      onSubmit={submit}
      submitLabel={half ? t('move.finish') : t(part ? 'move.savePart' : 'move.saveAll')}
      hideSubmit={!half && !target}
    >
      {half ? (
        <InlineMessage tone="danger" role="alert">
          <p className="font-semibold">{t('move.halfTitle')}</p>
          <p>{t(half.stays === null ? 'move.halfAll' : 'move.halfPart', { month: monthLabel(half.month), amount: say(half.stays ?? 0) })}</p>
        </InlineMessage>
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
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : later ? (
            <InlineMessage tone="info">
              <p>{t('move.noMonth')}</p>
              <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" disabled={creating} onClick={() => void create(later.next)}>
                {creating ? t('open.creating') : t('open.create', { month: monthLabel(later.next) })}
              </Button>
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
                <li>{part ? t('move.effect.stays', { amount: say(typed.stays), month: monthLabel(run.month) }) : t('move.effect.nothing', { month: monthLabel(run.month) })}</li>
                <li>{t('move.effect.rest', { amount: say(whole - typed.stays), month: monthLabel(target.month) })}</li>
                {hasFiles(entry) ? <li>{t(part ? 'move.effect.filesPart' : 'move.effect.filesAll')}</li> : null}
                {entry.code === PRIOR_OVERPAYMENT ? <li>{t('move.effect.consent')}</li> : null}
              </ul>
            </InlineMessage>
          ) : null}
        </>
      )}
      {half && failure ? <SaveFailureMessage failure={failure} /> : null}
    </FormDialog>
  );
}
