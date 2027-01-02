import { HistoryIcon, PencilIcon, RefreshCwIcon } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { formatSar, sarInputValue } from '@/modules/payroll/payrollModel';
import { RadioGroup, textareaClasses } from '@/modules/time/scheduleUi';
import { eosApi } from '../eosApi';
import type { Settlement } from '../eosTypes';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { type DraftDialogProps, type DraftSectionProps, MadeBy, SaveNotes, Section } from './DraftParts';
import { type AmountValues, type Part, amountStands, belowBy, checkAmount, partOf, refusalOf, sarOf } from './adjustModel';
import { useDraftSave } from './useDraftSave';

const PARTS: readonly Part[] = ['AWARD', 'LEAVE'];

/**
 * The award and the leave balance: what the system calculated, what is paid, and who set another amount and why. It is there without an
 * edit too: an amount that was set and taken back stands in the history, which whoever approves reads.
 */
export function AmountsSection({ settlement: s, editable, onOpen, onChange, onRecalculated, onDone, onReload }: DraftSectionProps & { onRecalculated: (now: Settlement) => void }) {
  const { t } = useEosTranslation();
  const [open, setOpen] = useState<Part | 'history' | null>(null);
  const show = (next: Part | 'history') => {
    onOpen();
    setOpen(next);
  };
  return (
    <Section
      title={t('adjust.amounts.title')}
      hint={editable ? t('adjust.amounts.hint') : undefined}
      action={
        <Button type="button" variant="ghost" size="sm" className="max-sm:h-11" onClick={() => show('history')}>
          <HistoryIcon aria-hidden="true" />
          {t('adjust.history.open')}
        </Button>
      }
    >
      <ul className="divide-y divide-border text-sm">
        {PARTS.map((part) => (
          <PartRow key={part} settlement={s} part={part} onEdit={editable ? () => show(part) : null} />
        ))}
      </ul>
      {open === 'history' ? <HistoryDialog settlement={s} onClose={() => setOpen(null)} /> : null}
      {open === 'AWARD' || open === 'LEAVE' ? (
        <AmountDialog
          settlement={s}
          part={open}
          onRead={onChange}
          onRecalculated={onRecalculated}
          onDone={(now) => {
            setOpen(null);
            onDone(now, t('adjust.amounts.saved'));
          }}
          onClose={(inDoubt) => {
            setOpen(null);
            if (inDoubt) onReload();
          }}
        />
      ) : null}
    </Section>
  );
}

function PartRow({ settlement, part, onEdit }: { settlement: Settlement; part: Part; onEdit: (() => void) | null }) {
  const { t } = useEosTranslation();
  const { calculated, paid, edit } = partOf(settlement, part);
  return (
    <li className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2 py-3">
      <div className="min-w-0 flex-1 basis-56">
        <p className="font-medium">{t(`adjust.part.${part}`)}</p>
        {edit ? (
          <>
            <p className="text-muted-foreground">
              {t('adjust.amounts.calculated')} <Money halalas={calculated} unit />
            </p>
            {edit.below_calculated > 0 ? (
              <p className="text-warning-fg">
                {t('adjust.amounts.below')} <Money halalas={edit.below_calculated} unit />
              </p>
            ) : null}
            <p className="break-words">
              <span className="text-muted-foreground">{t('adjust.reason')}: </span>
              {edit.reason}
            </p>
            <MadeBy by={edit.edited_by} at={edit.edited_at} />
          </>
        ) : (
          <p className="text-muted-foreground">{t('adjust.amounts.asCalculated')}</p>
        )}
        {edit?.outdated ? (
          <InlineMessage tone="warning" className="mt-2">
            {t('adjust.amounts.outdated')} <Money halalas={edit.made_for} unit />
          </InlineMessage>
        ) : null}
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <span className="font-semibold">
          <Money halalas={paid} unit />
        </span>
        {onEdit ? (
          <Button type="button" variant="outline" size="sm" className="max-sm:h-11" onClick={onEdit}>
            <PencilIcon aria-hidden="true" />
            {t('adjust.amounts.edit')} <span className="sr-only">{t(`adjust.part.${part}`)}</span>
          </Button>
        ) : null}
      </div>
    </li>
  );
}

/** Another edit stands than the one that was on the screen (409). */
const STALE = 'adjust.refused.STALE_VERSION';

function AmountDialog({ settlement, part, onRead, onRecalculated, onDone, onClose }: DraftDialogProps & { part: Part; onRecalculated: (now: Settlement) => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  // What was on the screen when it was opened: the server refuses when it is another amount by now.
  const [{ calculated, edit }, setSeen] = useState(() => partOf(settlement, part));
  const [values, setValues] = useState<AmountValues>({ back: false, amount: edit ? sarInputValue(edit.amount) : '', reason: '', accept: false });
  const { saving, errors, setErrors, refused, setRefused, failure, unsure, save } = useDraftSave({ settlement, fields: ['amount', 'reason', 'accept'] as const, onRead, onDone });
  const set = (change: Partial<AmountValues>) => setValues((current) => ({ ...current, ...change }));
  const [recalculation, setRecalculation] = useState<'running' | 'done' | 'looked' | ApiFailure | null>(null);
  const running = recalculation === 'running';
  const notes = useRef<HTMLDivElement>(null);
  // The button that was pressed is gone: on to what is checked next, the amount or the choice to go back.
  useEffect(() => {
    if (recalculation !== 'done' && recalculation !== 'looked') return;
    const form = notes.current?.closest('form');
    (form?.querySelector<HTMLElement>('input[name="amount"]') ?? form?.querySelector<HTMLElement>('input[name="what"]:checked'))?.focus();
  }, [recalculation]);
  // The amount somebody else saved meanwhile, once it was read.
  const present = partOf(settlement, part);
  const other = refused === STALE && present.edit?.id !== edit?.id ? present : null;
  const below = belowBy(values, calculated);
  const typed = values.back ? null : sarOf(values.amount);

  /** What stands now is what the next save answers to; what was typed stays, and a difference is accepted anew. */
  function goOnFrom(now: ReturnType<typeof partOf>) {
    setSeen(now);
    setValues((current) => ({ ...current, back: current.back && now.edit !== null, accept: false }));
    setRefused(null);
  }

  /** After a refusal: today's amount, with everything typed still there. */
  async function recalculate() {
    setRecalculation('running');
    const outcome = await callApi(() => eosApi.recalculate(client, settlement.id, {}));
    if (!outcome.ok) {
      const sentence = refusalOf(outcome.failure);
      setRecalculation(sentence ? null : outcome.failure);
      if (sentence) setRefused(sentence);
      return;
    }
    onRecalculated(outcome.data);
    const now = partOf(outcome.data, part);
    if (now.edit?.id !== edit?.id) {
      // Somebody else set an amount meanwhile: his is looked at first.
      setRecalculation(null);
      setRefused(STALE);
      return;
    }
    goOnFrom(now);
    setRecalculation('done');
  }

  function submit() {
    setRecalculation(null);
    const { errors: wrong, amount } = checkAmount(values, calculated, edit !== null);
    if (Object.keys(wrong).length > 0) {
      setErrors(wrong);
      return true;
    }
    const sent = { amount, reason: values.reason.trim() };
    return save(
      () => eosApi.setAmount(client, settlement.id, { part, ...sent, seen_calculated: calculated, expected_edit_id: edit?.id ?? null, accept_below_calculated: below > 0 && values.accept }),
      (now) => amountStands(now, part, sent),
    );
  }

  return (
    <FormDialog
      title={t(`adjust.amounts.dialog.${part}`)}
      description={
        <>
          {t('adjust.amounts.calculated')} <Money halalas={calculated} unit />
        </>
      }
      saving={saving || running}
      failure={typeof recalculation === 'object' ? (recalculation ?? failure) : failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(unsure)}
      onSubmit={submit}
      submitDisabled={refused !== null}
      submitLabel={unsure ? t('adjust.again') : t('adjust.amounts.save')}
    >
      <SaveNotes unsure={unsure} refused={refused === STALE ? (other ? null : 'adjust.refused.AMOUNT_CHANGED') : refused} />
      {other ? (
        <InlineMessage tone="warning" role="alert">
          <p>{t('adjust.amounts.changedByOther')}</p>
          <p className="font-medium">
            <Money halalas={other.paid} unit />
          </p>
          {other.edit ? (
            <>
              <p className="break-words">
                {t('adjust.reason')}: {other.edit.reason}
              </p>
              <MadeBy by={other.edit.edited_by} at={other.edit.edited_at} />
            </>
          ) : (
            <p>{t('adjust.amounts.asCalculated')}</p>
          )}
          <Button type="button" variant="outline" size="sm" className="mt-2 max-sm:h-11" onClick={() => {
            goOnFrom(other);
            setRecalculation('looked');
          }}>
            {t('adjust.amounts.goOn')}
          </Button>
        </InlineMessage>
      ) : null}
      {refused === 'adjust.refused.AMOUNTS_CHANGED' ? (
        <Button type="button" variant="outline" className="self-start max-md:h-11" disabled={running} onClick={() => void recalculate()}>
          <RefreshCwIcon aria-hidden="true" />
          {t('adjust.amounts.recalculate')}
        </Button>
      ) : null}
      <div ref={notes} role="status" className="empty:hidden">
        {recalculation === 'done' ? <InlineMessage tone="info">{t('adjust.amounts.recalculated')}</InlineMessage> : null}
      </div>
      <fieldset disabled={unsure || saving || running} className="contents">
        {edit ? (
          <RadioGroup
            legend={t('adjust.amounts.what')}
            name="what"
            value={values.back ? 'back' : 'other'}
            options={[
              { value: 'other', label: t('adjust.amounts.other') },
              { value: 'back', label: t('adjust.amounts.back') },
            ]}
            onChange={(what) => set({ back: what === 'back', accept: false })}
            disabled={unsure || saving}
          />
        ) : null}
        {values.back ? null : (
          <Field label={t('adjust.amounts.amount')} hint={t('adjust.amountHint')} required error={errors.amount ? t(errors.amount) : undefined}>
            {(control) => <Input {...control} name="amount" dir="ltr" inputMode="decimal" value={values.amount} onChange={(event) => set({ amount: event.target.value, accept: false })} />}
          </Field>
        )}
        <Field label={t('adjust.reason')} hint={t('adjust.amounts.reasonHint')} required error={errors.reason ? t(errors.reason) : undefined}>
          {(control) => <textarea {...control} name="reason" rows={3} className={textareaClasses} value={values.reason} onChange={(event) => set({ reason: event.target.value })} />}
        </Field>
        <div role="status" className="flex flex-col gap-2 empty:hidden">
          {below > 0 ? (
            <InlineMessage tone="warning">{t('adjust.amounts.belowNow', { amount: formatSar(below) })}</InlineMessage>
          ) : typed !== null && typed > calculated ? (
            <InlineMessage tone="info">{t('adjust.amounts.aboveNow', { amount: formatSar(typed - calculated) })}</InlineMessage>
          ) : null}
        </div>
        {below > 0 ? <Accept checked={values.accept} error={errors.accept ? t(errors.accept) : undefined} onChange={(accept) => set({ accept })} /> : null}
      </fieldset>
    </FormDialog>
  );
}

function Accept({ checked, error, onChange }: { checked: boolean; error?: string; onChange: (checked: boolean) => void }) {
  const { t } = useEosTranslation();
  const id = useId();
  return (
    <div className="flex flex-col gap-1 text-sm">
      <label className="flex min-h-11 items-center gap-2 font-medium">
        <input
          type="checkbox"
          name="accept"
          className="size-4 shrink-0 accent-primary"
          checked={checked}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? id : undefined}
          onChange={(event) => onChange(event.target.checked)}
        />
        {t('adjust.amounts.accept')}
      </label>
      {error ? (
        <p id={id} className="text-danger-fg">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** Every amount that was set by hand, in the order it happened; the first of each part is the calculated one. */
function HistoryDialog({ settlement, onClose }: { settlement: Settlement; onClose: () => void }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const load = useApiLoad(() => eosApi.amountHistory(client, settlement.id), [client, settlement.id]);
  const [opener] = useState(() => document.activeElement);
  const rows = load.state.status === 'ready' ? load.state.data.items : [];
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent
        closeLabel={t('adjust.close')}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
        }}
      >
        <DialogTitle>{t('adjust.history.title')}</DialogTitle>
        <DialogDescription>{t('adjust.history.hint')}</DialogDescription>
        {load.state.status === 'loading' ? <LoadingState lines={4} /> : null}
        {load.state.status === 'failed' ? <ApiFailureState failure={load.state.failure} onRetry={load.reload} /> : null}
        {load.state.status === 'ready' && rows.length === 0 ? <p className="text-sm text-muted-foreground">{t('adjust.history.none')}</p> : null}
        {(['AWARD', 'LEAVE', 'COMPENSATION'] as const).map((part) => {
          const mine = rows.filter((row) => row.part === part);
          if (mine.length === 0) return null;
          return (
            <section key={part} aria-label={t(`adjust.part.${part}`)} className="text-sm">
              <h3 className="font-semibold">{t(`adjust.part.${part}`)}</h3>
              <ol className="divide-y divide-border">
                {mine.map((row, index) => (
                  <li key={`${row.at}-${index}`} className="flex flex-wrap items-start justify-between gap-x-4 py-2">
                    <div className="min-w-0 flex-1 basis-48">
                      {index === 0 ? (
                        <p>{t('adjust.history.system')}</p>
                      ) : (
                        <>
                          <p>{t(row.is_calculated ? 'adjust.history.back' : 'adjust.history.set')}</p>
                          {row.reason ? (
                            <p className="break-words">
                              <span className="text-muted-foreground">{t('adjust.reason')}: </span>
                              {row.reason}
                            </p>
                          ) : null}
                          {row.is_calculated ? null : (
                            <p className="text-muted-foreground">
                              {t('adjust.history.calculatedThen')} <Money halalas={row.calculated} unit />
                            </p>
                          )}
                          <MadeBy by={row.by} at={row.at} />
                        </>
                      )}
                    </div>
                    <span className="font-medium">
                      <Money halalas={row.amount} unit />
                    </span>
                  </li>
                ))}
              </ol>
            </section>
          );
        })}
      </DialogContent>
    </Dialog>
  );
}
