import { PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useId, useRef, useState } from 'react';
import { Attachments } from '@/components/attachments';
import { ApiFailureState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { EntryNameField } from '@/modules/payroll/EntryNameField';
import { EntryNamesLink } from '@/modules/payroll/EntryNamesLink';
import { nameKey, takenLine } from '@/modules/payroll/entryName';
import { waysInForce } from '@/modules/payroll/paySettings/items/additionWays';
import { sarInputValue } from '@/modules/payroll/payrollModel';
import type { EntryName } from '@/modules/payroll/payrollTypes';
import { usePayrollTranslation } from '@/modules/payroll/usePayrollTranslation';
import { textareaClasses } from '@/modules/time/scheduleUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { eosApi } from '../eosApi';
import type { EntryKind, Settlement, SettlementEntry } from '../eosTypes';
import { Money } from '../eosUi';
import { paidBy } from '../months/monthsModel';
import { useEosTranslation } from '../useEosTranslation';
import { type DraftDialogProps, type DraftSectionProps, FilesButton, FilesDialog, MadeBy, SaveNotes, Section, useFilesAfterSave } from './DraftParts';
import { RequestOf, UnpaidRequests } from './UnpaidRequests';
import { type EntryValues, type EntryWay, FILES_OF, MOST, NOTE_MAX, WAYS, added, checkEntry, entriesOf, isEntry, isOutside } from './adjustModel';
import { useDraftSave } from './useDraftSave';
import { useItemNames } from './useItemNames';

const KINDS: readonly EntryKind[] = ['ADDITION', 'DEDUCTION'];
type Open = { what: 'add'; kind: EntryKind } | { what: 'edit' | 'delete' | 'files'; entry: SettlementEntry };

/**
 * The additions and deductions of the settlement: typed by HR, or for an approved trip or tickets. No payroll run has them. They are paid or
 * taken with it, except an addition that is paid by hand outside it.
 */
export function EntriesSection({ settlement: s, rest, editable, onOpen, onChange, onDone, onReload }: DraftSectionProps) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [open, setOpen] = useState<Open | null>(null);
  const entries = entriesOf(s);
  if (!editable && entries.length === 0 && open === null) return null;
  const show = (next: Open) => {
    onOpen();
    setOpen(next);
  };
  const nameOf = (entry: SettlementEntry) => pick(entry.name_ar, entry.name_en ?? '');
  const full = entries.length >= MOST;
  const dialog = {
    settlement: s,
    onRead: onChange,
    onClose: (inDoubt: boolean) => {
      setOpen(null);
      if (inDoubt) onReload();
    },
  };
  const done = (said: string) => (now: Settlement) => {
    setOpen(null);
    onDone(now, t(said));
  };

  return (
    <Section title={t('adjust.entries.title')} hint={editable ? t('adjust.entries.hint') : undefined}>
      {editable ? <UnpaidRequests settlement={s} room={MOST - entries.length} onRead={onChange} onDone={(now, said) => done(said)(now)} /> : null}
      {KINDS.map((kind) => {
        const mine = entries.filter((entry) => entry.kind === kind);
        if (mine.length === 0 && !editable) return null;
        return (
          <section key={kind} aria-label={t(`adjust.entries.kind.${kind}`)} className="flex flex-col gap-1 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h3 className="font-semibold">{t(`adjust.entries.kind.${kind}`)}</h3>
              {mine.length > 0 ? (
                <span className="font-semibold">
                  <Money halalas={kind === 'ADDITION' ? (s.additions_total ?? 0) : (s.deductions_total ?? 0)} negative={kind === 'DEDUCTION'} unit />
                </span>
              ) : null}
            </div>
            {kind === 'ADDITION' && (s.additions_outside_total ?? 0) > 0 ? (
              <p className="flex flex-wrap justify-between gap-2">
                <span>{t('adjust.way.outsideTotal')}</span>
                <Money halalas={s.additions_outside_total ?? 0} unit />
              </p>
            ) : null}
            {mine.length === 0 ? <p className="text-muted-foreground">{t(`adjust.entries.none.${kind}`)}</p> : null}
            <ul className="divide-y divide-border">
              {mine.map((entry) => (
                <li key={entry.id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1 py-2">
                  <div className="min-w-0 flex-1 basis-48">
                    <p className="font-medium break-words">{nameOf(entry)}</p>
                    <RequestOf entry={entry} />
                    {isOutside(entry) ? <p>{t('adjust.way.isOutside')}</p> : null}
                    {entry.note ? <p className="break-words">{entry.note}</p> : null}
                    <MadeBy by={entry.created_by} at={entry.created_at} />
                  </div>
                  <span className="font-medium">
                    <Money halalas={entry.amount} negative={kind === 'DEDUCTION'} unit />
                  </span>
                  <div className="flex basis-full flex-wrap gap-1 empty:hidden">
                    <FilesButton record={entry} editable={editable} of={nameOf(entry)} onOpen={() => show({ what: 'files', entry })} />
                    {editable ? (
                      <>
                        <Button type="button" variant="ghost" size="sm" className="max-sm:h-11" onClick={() => show({ what: 'edit', entry })}>
                          <PencilIcon aria-hidden="true" />
                          {t('adjust.edit')} <span className="sr-only">{nameOf(entry)}</span>
                        </Button>
                        <Button type="button" variant="ghost" size="sm" className="max-sm:h-11" onClick={() => show({ what: 'delete', entry })}>
                          <Trash2Icon aria-hidden="true" />
                          {t('adjust.delete')} <span className="sr-only">{nameOf(entry)}</span>
                        </Button>
                      </>
                    ) : null}
                  </div>
                </li>
              ))}
            </ul>
            {editable ? (
              <Button type="button" variant="outline" size="sm" className="self-start max-sm:h-11" disabled={full} onClick={() => show({ what: 'add', kind })}>
                <PlusIcon aria-hidden="true" />
                {t(`adjust.entries.add.${kind}`)}
              </Button>
            ) : null}
          </section>
        );
      })}
      {editable && full ? <p className="text-sm text-muted-foreground">{t('adjust.entries.full', { n: MOST })}</p> : null}
      {open?.what === 'add' ? <AddEntryDialog {...dialog} kind={open.kind} onDone={done('adjust.entries.added')} /> : null}
      {open?.what === 'edit' ? <EditEntryDialog {...dialog} entry={open.entry} name={nameOf(open.entry)} onDone={done('adjust.entries.changed')} /> : null}
      {open?.what === 'delete' ? <DeleteEntryDialog {...dialog} rest={rest} entry={open.entry} name={nameOf(open.entry)} onDone={done('adjust.entries.deleted')} /> : null}
      {open?.what === 'files' ? (
        <FilesDialog
          kind="entry"
          id={open.entry.id}
          title={t('adjust.files.title', { name: nameOf(open.entry) })}
          editable={editable}
          onClose={() => {
            setOpen(null);
            if (editable) void callApi(() => eosApi.get(client, s.id)).then((now) => (now.ok ? onChange(now.data) : undefined));
          }}
        />
      ) : null}
    </Section>
  );
}

function AddEntryDialog({ settlement, kind, onRead, onDone, onClose }: DraftDialogProps & { kind: EntryKind }) {
  const { t } = useEosTranslation();
  const { t: payroll } = usePayrollTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [before] = useState(() => entriesOf(settlement));
  const [values, setValues] = useState<EntryValues>({ name: '', code: '', amount: '', note: '' });
  const [way, setWay] = useState<EntryWay | null>(null);
  const [picked, setPicked] = useState<EntryName | null>(null);
  const files = useFilesAfterSave((now, withFiles) => {
    if (!withFiles) return onDone(now);
    // The files came after the record: their number is read again.
    void callApi(() => eosApi.get(client, settlement.id)).then((fresh) => onDone(fresh.ok ? fresh.data : now));
  });
  /** What was sent: the new record is found by it. */
  const sent = useRef<{ code: string; amount: number; note: string | null; payment_way?: EntryWay | null }>({ code: '', amount: 0, note: null });
  const { saving, errors, setErrors, refused, failure, unsure, save } = useDraftSave({
    settlement,
    fields: ['code', 'amount', 'note'] as const,
    onRead,
    onDone: (now) => files.finish(now, added(entriesOf(now), before, isEntry(kind, sent.current))?.id ?? null),
  });
  const names = useItemNames(settlement.id, kind, picked ? '' : values.name, !files.saved);
  const labelOf = (item: EntryName) => pick(item.name_ar, item.name_en ?? '');
  const set = (change: Partial<EntryValues>) => setValues((current) => ({ ...current, ...change }));
  // A name typed in full is the offered one.
  const typed = picked ?? (values.name.trim() ? (names.items.find((one) => [one.name_ar, one.name_en ?? ''].some((name) => name && nameKey(name) === nameKey(values.name))) ?? null) : null);
  const twice = takenLine(typed?.also_taken_by_system);
  // What the item says, until he chooses; null: nobody said.
  const standard = kind === 'ADDITION' && typed?.payment_way ? waysInForce(typed).default : null;
  const chosenWay = kind === 'ADDITION' ? (way ?? standard) : null;

  function submit() {
    const checked = checkEntry({ ...values, code: typed?.code ?? '', way: chosenWay });
    const { body } = checked;
    if (!body) {
      setErrors(checked.errors);
      return true;
    }
    if (!unsure) sent.current = body;
    return save((key) => eosApi.addEntry(client, settlement.id, { kind, ...body, idempotency_key: key }), (now) => added(entriesOf(now), before, isEntry(kind, body)) !== null);
  }
  const locked = unsure || saving || files.saved;

  return (
    <FormDialog
      title={t(`adjust.entries.add.${kind}`)}
      description={t(chosenWay === 'OUTSIDE_RUN' ? 'adjust.way.about.OUTSIDE_RUN' : 'adjust.entries.paidHere')}
      saving={saving || files.uploading}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => (files.saved ? files.close() : onClose(unsure))}
      onSubmit={submit}
      submitDisabled={refused !== null}
      hideSubmit={files.saved}
      dismissLabel={files.saved ? t('adjust.files.done') : undefined}
      submitLabel={unsure ? t('adjust.again') : t('adjust.save')}
    >
      <SaveNotes unsure={unsure} refused={refused} />
      <fieldset disabled={locked} className="contents">
        <Field label={t('adjust.entries.name')} hint={t('adjust.entries.nameHint')} required error={errors.code ? t(errors.code) : undefined}>
          {(control) => (
            <EntryNameField
              control={control}
              value={values.name}
              items={names.items}
              labelOf={labelOf}
              onType={(name) => {
                setPicked(null);
                set({ name });
              }}
              onPick={(item) => {
                setPicked(item);
                set({ name: labelOf(item) });
              }}
            />
          )}
        </Field>
        <div role="status" className="flex flex-col gap-2 empty:hidden">
          {names.settled && names.items.length === 0 && values.name.trim() ? <p className="text-sm text-muted-foreground">{t('adjust.entries.noMatch')}</p> : null}
          {twice ? <InlineMessage tone="warning">{twice === 'ADD_READY_BUSINESS_TRIP' ? t('adjust.entries.tripHere') : twice === 'ADD_READY_FLIGHT_TICKET' ? t('adjust.entries.ticketHere') : payroll(`names.twice.${twice}`)}</InlineMessage> : null}
        </div>
        {names.failure ? <ApiFailureState failure={names.failure} onRetry={names.again} /> : null}
        <EntryNamesLink />
        <AmountAndNote values={values} errors={errors} onChange={set} />
        {kind === 'ADDITION' && typed ? <WayField value={chosenWay} standard={standard} onChange={setWay} /> : null}
      </fieldset>
      <Attachments ownerType={FILES_OF.entry} ownerId={files.id} onSummaryChange={files.onSummaryChange} />
      {files.saved ? null : <p className="text-xs text-muted-foreground">{t('adjust.files.audience')}</p>}
      <div role="status">{files.said ? <InlineMessage tone={files.uploading ? 'success' : 'warning'}>{t(files.said)}</InlineMessage> : null}</div>
    </FormDialog>
  );
}

/** How an addition is paid: both are free to choose, whatever its item says. */
function WayField({ value, standard = null, onChange }: { value: EntryWay | null; standard?: EntryWay | null; onChange: (way: EntryWay) => void }) {
  const { t } = useEosTranslation();
  const id = useId();
  return (
    <fieldset className="flex min-w-0 flex-col gap-1">
      <legend className="mb-1 text-sm font-medium">{t('adjust.way.label')}</legend>
      {WAYS.map((way) => (
        <div key={way}>
          <label className="flex min-h-(--control-height) items-center gap-2 text-sm max-sm:min-h-11">
            <input type="radio" name={`${id}-way`} className="size-4 shrink-0 accent-primary" aria-describedby={`${id}-${way}`} checked={value === way} onChange={() => onChange(way)} />
            {t(`adjust.way.${way}`)} {standard === way ? <span className="text-muted-foreground">({t('adjust.way.standard')})</span> : null}
          </label>
          <p id={`${id}-${way}`} className="ps-6 text-xs text-muted-foreground">
            {t(`adjust.way.about.${way}`)}
          </p>
        </div>
      ))}
      {value === null ? <p className="text-xs text-muted-foreground">{t('adjust.way.unknown')}</p> : null}
    </fieldset>
  );
}

function AmountAndNote({ values, errors, fixed, onChange }: { values: Pick<EntryValues, 'amount' | 'note'>; errors: Partial<Record<'amount' | 'note', string>>; /** The amount of a request: shown, not changed. */ fixed?: number; onChange: (change: Partial<Pick<EntryValues, 'amount' | 'note'>>) => void }) {
  const { t } = useEosTranslation();
  return (
    <>
      {fixed !== undefined ? (
        <p className="text-sm">
          {t('adjust.entries.amount')}: <Money halalas={fixed} unit />. {t('adjust.requests.fixed')}
        </p>
      ) : (
        <Field label={t('adjust.entries.amount')} hint={t('adjust.amountHint')} required error={errors.amount ? t(errors.amount) : undefined}>
          {(control) => <Input {...control} name="amount" dir="ltr" inputMode="decimal" value={values.amount} onChange={(event) => onChange({ amount: event.target.value })} />}
        </Field>
      )}
      <Field label={t('adjust.entries.note')} hint={t('adjust.entries.noteHint', { max: NOTE_MAX })} error={errors.note ? t(errors.note) : undefined}>
        {(control) => <textarea {...control} name="note" rows={2} className={textareaClasses} value={values.note} onChange={(event) => onChange({ note: event.target.value })} />}
      </Field>
    </>
  );
}

function EditEntryDialog({ settlement, entry, name, onRead, onDone, onClose }: DraftDialogProps & { entry: SettlementEntry; name: string }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const [values, setValues] = useState({ amount: sarInputValue(entry.amount), note: entry.note ?? '' });
  const [way, setWay] = useState<EntryWay | null>(entry.payment_way ?? null);
  const { saving, errors, setErrors, refused, failure, unsure, save } = useDraftSave({ settlement, fields: ['amount', 'note'] as const, onRead, onDone });

  function submit() {
    const { errors: wrong, body } = checkEntry({ ...values, name, code: entry.code, way });
    if (!body) {
      setErrors(wrong);
      return true;
    }
    return save(
      () => eosApi.changeEntry(client, settlement.id, entry.id, { amount: body.amount, note: body.note, payment_way: body.payment_way, expected_version: entry.version }),
      (now) => entriesOf(now).some((one) => one.id === entry.id && one.version === entry.version + 1 && isEntry(entry.kind, body)(one)),
    );
  }

  return (
    <FormDialog
      title={t('adjust.entries.editTitle', { name })}
      description={t(entry.request ? 'adjust.requests.editHint' : 'adjust.entries.editHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={() => onClose(unsure)}
      onSubmit={submit}
      submitDisabled={refused !== null}
      submitLabel={unsure ? t('adjust.again') : t('adjust.save')}
    >
      <SaveNotes unsure={unsure} refused={refused} />
      <fieldset disabled={unsure || saving} className="contents">
        <AmountAndNote values={values} errors={errors} fixed={entry.request ? entry.amount : undefined} onChange={(change) => setValues((current) => ({ ...current, ...change }))} />
        {entry.kind === 'ADDITION' ? <WayField value={way} onChange={setWay} /> : null}
      </fieldset>
    </FormDialog>
  );
}

function DeleteEntryDialog({ settlement, rest, entry, name, onRead, onDone, onClose }: DraftDialogProps & Pick<DraftSectionProps, 'rest'> & { entry: SettlementEntry; name: string }) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const { saving, refused, failure, unsure, save } = useDraftSave({ settlement, fields: [] as const, onRead, onDone });
  const month = useMonthLabel();
  const months = paidBy(settlement, entry.id);
  const unknown = months.length === 0 && entry.kind === 'ADDITION' && rest !== undefined && rest !== 'known';
  return (
    <FormDialog
      title={t('adjust.entries.deleteTitle', { name })}
      description={
        <>
          <Money halalas={entry.amount} unit />. {t('adjust.entries.deleteHint')}
          {entry.request ? ` ${t('adjust.requests.deleteHint')}` : null}
          {months.length > 0 ? ` ${t('months.opensAgain', { months: months.map(month).join(t('months.and')) })}` : null}
          {unknown ? ` ${t('months.maybeEntry')}` : null}
        </>
      }
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={() => onClose(unsure)}
      onSubmit={() => save(() => eosApi.deleteEntry(client, settlement.id, entry.id, entry.version), (now) => !entriesOf(now).some(({ id }) => id === entry.id))}
      submitDisabled={refused !== null}
      submitLabel={unsure ? t('adjust.again') : t('adjust.deleteYes')}
      submitVariant="destructive"
    >
      <SaveNotes unsure={unsure} refused={refused} />
    </FormDialog>
  );
}
