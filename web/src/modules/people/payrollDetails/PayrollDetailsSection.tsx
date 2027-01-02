import { todayCivilDate } from '@datropix/date-utils';
import { LandmarkIcon, PencilIcon, ShieldCheckIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMoney } from '../ContractDialog';
import { mayCorrect } from '@/modules/payroll/correctionModel';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { useMonthLabel } from '@/modules/time/timeUi';
import { FormDialog } from '../FormDialog';
import { PEOPLE_PATHS } from '../paths';
import { DetailList, Ltr, masked } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { ReasonField } from '../reviews/ReasonField';
import {
  DATED_VALUES,
  DESTINATION_FIELDS,
  type DatedFacts,
  type DetailsPart,
  type DetailsErrors,
  type ValueField,
  type DetailsValues,
  type PayrollDetails,
  type PayrollDetailsInput,
  GOSI_CASES,
  REGISTERED,
  type RevealField,
  SALARY_DESTINATIONS,
  type SalaryDestination,
  accountGap,
  asksCase,
  asksFrom,
  changesFacts,
  changesShares,
  detailsServerErrors,
  detailsValues,
  droppedNumber,
  errorFieldOf,
  fromHint,
  gosiParts,
  heldToday,
  isAssumed,
  isOnFile,
  isOvertaken,
  lastFour,
  laterFacts,
  maskedNumber,
  needsReason,
  overFresh,
  priorOf,
  registeredOf,
  timelineOf,
  toDetailsInput,
  validateDetails,
} from './payrollDetailsModel';

const load = (client: ReturnType<typeof useApiClient>, employeeId: string) =>
  client.GET('/v1/people/employees/{employee_id}/payroll-details', { params: { path: { employee_id: employeeId } } });
const save = (client: ReturnType<typeof useApiClient>, employeeId: string, body: PayrollDetailsInput) =>
  client.PUT('/v1/people/employees/{employee_id}/payroll-details', { params: { path: { employee_id: employeeId } }, body });

/** What a save did; `locked` = the closed months from the first one that reads otherwise on. */
interface SavedNotice {
  part: DetailsPart;
  text: string;
  locked: NonNullable<PayrollDetails['gosi_locked_months']>;
}

/**
 * Where the salary of one employee goes (bank account in the Kingdom, payroll card, account abroad or cash) and, in a part of
 * its own, his facts at the social insurance (T-0244 S8, T-0291), in his file's Pay tab. The server sends the numbers masked
 * (#818) and they are shown to the last 4; they stay in this section's state only and are never logged or stored in the browser.
 */
export function PayrollDetailsSection({ employeeId, saudi }: { employeeId: string; saudi: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const details = useApiLoad(() => load(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState<DetailsPart | null>(null);
  const [notice, setNotice] = useState<SavedNotice | null>(null);
  // A new read drops every number shown whole (the view remounts).
  const [revision, setRevision] = useState(0);
  const mayWrite = can(PERMISSION.employeeWrite);
  const mayReveal = can(PERMISSION.payrollDetailsReveal);
  const ready = details.state.status === 'ready' ? details.state.data : null;
  const head = {
    employeeId,
    onEdit:
      mayWrite && ready
        ? (part: DetailsPart) => {
            setNotice(null);
            setEditing(part);
          }
        : null,
    notice,
  };

  return (
    <>
      {/* One read for both: while it runs or fails, the first part says so. */}
      <Part part="insurance" {...head}>
        {details.state.status === 'loading' ? <LoadingState lines={3} label={t('payrollDetails.loading')} /> : null}
        {details.state.status === 'failed' ? <ApiFailureState failure={details.state.failure} onRetry={details.reload} headingLevel={3} /> : null}
        {ready ? <InsuranceView key={revision} details={ready} employeeId={employeeId} saudi={saudi} mayReveal={mayReveal} /> : null}
      </Part>
      {ready ? (
        <Part part="destination" {...head}>
          <DestinationView key={revision} details={ready} employeeId={employeeId} mayWrite={mayWrite} mayReveal={mayReveal} />
        </Part>
      ) : null}
      {editing && ready ? (
        <DetailsDialog
          part={editing}
          employeeId={employeeId}
          saudi={saudi}
          details={ready}
          onClose={(outdated) => {
            setEditing(null);
            if (outdated) details.reload();
          }}
          onSaved={(saved, recalculates) => {
            details.setData(saved);
            setRevision((value) => value + 1);
            setEditing(null);
            setNotice({ part: editing, text: t(editing === 'destination' ? 'payrollDetails.saved' : recalculates ? 'payrollDetails.insurance.savedShares' : 'payrollDetails.insurance.saved'), locked: saved.gosi_locked_months ?? [] });
          }}
        />
      ) : null}
    </>
  );
}

function Part({ part, employeeId, onEdit, notice, children }: { part: DetailsPart; employeeId: string; onEdit: ((part: DetailsPart) => void) | null; notice: SavedNotice | null; children: ReactNode }) {
  const { t } = usePeopleTranslation();
  const own = part === 'destination' ? 'payrollDetails' : 'payrollDetails.insurance';
  const id = `payroll-details-${part}`;
  const Icon = part === 'destination' ? LandmarkIcon : ShieldCheckIcon;
  return (
    <section aria-labelledby={id} className="flex flex-col gap-4 rounded-card border border-border p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 id={id} className="flex items-center gap-2 text-base font-semibold">
            <Icon className="size-4" aria-hidden="true" />
            {t(`${own}.title`)}
          </h2>
          <p className="text-sm text-muted-foreground">{t(`${own}.about`)}</p>
        </div>
        {onEdit ? (
          <Button type="button" variant="outline" size="sm" onClick={() => onEdit(part)}>
            <PencilIcon aria-hidden="true" />
            {t(`${own}.edit`)}
          </Button>
        ) : null}
      </div>
      <div role="status" aria-live="polite" className="empty:hidden">
        {notice?.part === part ? <InlineMessage tone="success">{notice.text}</InlineMessage> : null}
      </div>
      {notice?.part === part && notice.locked.length > 0 ? <LockedMonths months={notice.locked} employeeId={employeeId} /> : null}
      {children}
    </section>
  );
}

/** The closed months from the first one the saved facts change: each stays as it was paid. Whether its shares differ, its correction says. */
function LockedMonths({ months, employeeId }: { months: SavedNotice['locked']; employeeId: string }) {
  const { t } = usePeopleTranslation();
  const monthLabel = useMonthLabel();
  const { can } = usePermissions();
  const corrects = mayCorrect({ can });
  return (
    <InlineMessage tone="warning">
      <p>{t('payrollDetails.insurance.locked')}</p>
      <ul className="mt-2 flex flex-wrap gap-x-4 gap-y-1">
        {months.map(({ run_id, month }) => (
          <li key={run_id}>
            {corrects ? (
              <Link href={PAYROLL_PATHS.correct(run_id, employeeId)} className="font-medium underline underline-offset-4">
                {t('payrollDetails.insurance.correctMonth', { month: monthLabel(month) })}
              </Link>
            ) : (
              monthLabel(month)
            )}
          </li>
        ))}
      </ul>
    </InlineMessage>
  );
}

/** «مسجل — متقاعد»: what one entry of the timeline says; and from when it holds. */
function useDatedWords() {
  const { t } = usePeopleTranslation();
  const monthLabel = useMonthLabel();
  return {
    facts: ({ gosi_registered, gosi_case }: Pick<DatedFacts, 'gosi_registered' | 'gosi_case'>) =>
      [t(`payrollDetails.registered.${registeredOf(gosi_registered)}`), ...(gosi_registered !== false && gosi_case ? [t(`payrollDetails.case.${gosi_case}`)] : [])].join(' · '),
    month: (day: string) => monthLabel(day.slice(0, 7)),
    from: (day: string | null) => (day === null ? t('payrollDetails.from.BEGINNING') : t('payrollDetails.from.month', { month: monthLabel(day.slice(0, 7)) })),
  };
}

/** His registration and case over the months, when they do not simply hold for all of them. */
function InsuranceTimeline({ timeline }: { timeline: readonly DatedFacts[] }) {
  const { t } = usePeopleTranslation();
  const words = useDatedWords();
  const id = useId();
  const first = timeline[0]?.applies_from;
  if (!timeline.some(({ applies_from }) => applies_from)) return null;
  return (
    <div className="flex flex-col gap-2">
      <h3 id={id} className="text-sm font-medium">
        {t('payrollDetails.insurance.timeline')}
      </h3>
      <ol aria-labelledby={id} className="flex flex-col gap-1 text-sm">
        {first ? (
          <li className="text-muted-foreground">
            {t('payrollDetails.from.before', { month: words.month(first) })}: {t('payrollDetails.registered.UNKNOWN')}
          </li>
        ) : null}
        {timeline.map((one) => (
          <li key={one.applies_from ?? ''} className={one.holds_today ? 'font-medium' : undefined} aria-current={one.holds_today ? 'date' : undefined}>
            {words.from(one.applies_from)}: {words.facts(one)}
            {one.holds_today ? <span className="text-muted-foreground"> ({t('payrollDetails.insurance.today')})</span> : null}
          </li>
        ))}
      </ol>
    </div>
  );
}

/**
 * A masked number with «اعرض الرقم» for a reader with `people.payroll_details.reveal`: the whole number is asked for
 * (each call is audited), shown in place and dropped on «أخفِ الرقم» or when the view goes away. Never stored.
 */
function RevealNumber({ employeeId, field, value, mayReveal }: { employeeId: string; field: RevealField; value: string | null; mayReveal: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [whole, setWhole] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  // The server answers null when the number was removed since this read (u840-7).
  const [gone, setGone] = useState(false);
  if (!value) return null;

  async function reveal() {
    if (busy) return;
    setBusy(true);
    setFailure(null);
    setGone(false);
    const outcome = await callApi(() =>
      client.POST('/v1/people/employees/{employee_id}/payroll-details/reveal', { params: { path: { employee_id: employeeId } }, body: { field } }),
    );
    setBusy(false);
    if (!outcome.ok) setFailure(outcome.failure);
    else if (outcome.data.value === null) setGone(true);
    else setWhole(outcome.data.value);
  }

  return (
    <span className="inline-flex flex-wrap items-center gap-2" data-reveal={field}>
      {whole ? <Ltr>{whole}</Ltr> : masked(value)}
      {mayReveal ? (
        // Never `disabled` while busy: the focused button would drop focus to the page (u840-5).
        <Button type="button" variant="link" size="sm" className="h-auto p-0" aria-disabled={busy} onClick={() => (whole ? setWhole(null) : void reveal())}>
          {whole ? t('payrollDetails.hideNumber') : t('payrollDetails.showNumber')}
        </Button>
      ) : null}
      {failure || gone ? (
        <span className="text-xs font-medium text-danger-fg" role="alert">
          {t(gone ? 'payrollDetails.revealNone' : failure?.kind === 'denied' ? 'payrollDetails.revealDenied' : 'payrollDetails.revealFailed')}
        </span>
      ) : null}
    </span>
  );
}

function DestinationView({
  details,
  employeeId,
  mayWrite,
  mayReveal,
}: {
  details: PayrollDetails;
  employeeId: string;
  mayWrite: boolean;
  mayReveal: boolean;
}) {
  const { t } = usePeopleTranslation();
  const destination = details.salary_destination;
  const gap = accountGap(details);
  const account: Array<{ label: string; value: ReactNode }> =
    destination === 'BANK_ACCOUNT_KSA'
      ? [
          {
            label: t('payrollDetails.field.iban'),
            value: details.has_iban ? (
              <span className="inline-flex flex-wrap items-center gap-2">
                {details.iban_masked ? (
                  <RevealNumber employeeId={employeeId} field="IBAN" value={details.iban_masked} mayReveal={mayReveal} />
                ) : (
                  t('payrollDetails.ibanOnFile')
                )}
                {mayWrite ? (
                  <Link href={PEOPLE_PATHS.editEmployee(employeeId, 'iban')} className="font-medium text-primary underline underline-offset-4">
                    {t('payrollDetails.changeIban')}
                  </Link>
                ) : null}
              </span>
            ) : null,
          },
        ]
      : destination === 'PAYROLL_CARD'
        ? [
            {
              label: t('payrollDetails.field.payroll_card_number'),
              value: (
                <RevealNumber employeeId={employeeId} field="PAYROLL_CARD_NUMBER" value={details.payroll_card_number_masked} mayReveal={mayReveal} />
              ),
            },
          ]
        : destination === 'FOREIGN_BANK_ACCOUNT'
          ? [
              {
                label: t('payrollDetails.field.foreign_account'),
                value: <RevealNumber employeeId={employeeId} field="FOREIGN_ACCOUNT" value={details.foreign_account_masked} mayReveal={mayReveal} />,
              },
              { label: t('payrollDetails.field.foreign_bank_bic'), value: details.foreign_bank_bic ? <Ltr>{details.foreign_bank_bic}</Ltr> : null },
              { label: t('payrollDetails.field.foreign_bank_name'), value: details.foreign_bank_name },
            ]
          : [];
  return (
    <div className="flex flex-col gap-4">
      <DetailList
        items={[
          { label: t('payrollDetails.field.salary_destination'), value: t(`payrollDetails.destination.${destination}`) },
          ...account,
        ]}
      />
      {gap ? (
        <InlineMessage tone={gap === 'cash' ? 'info' : 'warning'} role="status">
          <p>{t(`payrollDetails.gap.${gap}`)}</p>
          {gap === 'noIban' ? (
            <Link href={PEOPLE_PATHS.editEmployee(employeeId, 'iban')} className="font-medium underline underline-offset-4">
              {t('payrollDetails.addIban')}
            </Link>
          ) : null}
        </InlineMessage>
      ) : null}
    </div>
  );
}

/** What HR recorded about him at the social insurance, and on what the shares rest when something is missing (T-0291). */
function InsuranceView({ details, employeeId, saudi, mayReveal }: { details: PayrollDetails; employeeId: string; saudi: boolean; mayReveal: boolean }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const money = useMoney();
  const wage = (field: 'gosi_registered_basic' | 'gosi_registered_housing' | 'gosi_registered_commission' | 'gosi_registered_wage') => {
    const value = details[field];
    return { label: t(`payrollDetails.field.${field}`), value: value === null ? null : money(value) };
  };
  const timeline = timelineOf(details);
  const today = heldToday(details);
  // Registered from a later month: his number and date are shown already.
  const off = today.gosi_registered === false && details.gosi_registered === false;
  const reason = details.gosi_change_reason ? [{ label: t('payrollDetails.field.gosi_last_reason'), value: details.gosi_change_reason }] : [];
  return (
    <div className="flex flex-col gap-4">
      {/* The answer everything below hangs on, on a row of its own. What is kept of somebody not registered is in the form. */}
      <DetailList columns={2} items={[{ label: t('payrollDetails.field.gosi_registered'), value: t(`payrollDetails.registered.${registeredOf(today.gosi_registered)}`) }]} />
      <InsuranceTimeline timeline={timeline} />
      <DetailList
        columns={2}
        items={
          off
            ? reason
            : [
                { label: t('payrollDetails.field.gosi_number'), value: details.gosi_number_masked ? <RevealNumber employeeId={employeeId} field="GOSI_NUMBER" value={details.gosi_number_masked} mayReveal={mayReveal} /> : null },
                { label: t('payrollDetails.field.gosi_registered_on'), value: details.gosi_registered_on ? dates.civil(details.gosi_registered_on) : null },
                ...(today.gosi_registered !== false && (saudi || today.gosi_case) ? [{ label: t('payrollDetails.field.gosi_case'), value: t(`payrollDetails.case.${today.gosi_case ?? 'UNKNOWN'}`) }] : []),
                // Which law he is under is a question about a Saudi only.
                ...(saudi ? [{ label: t('payrollDetails.field.gosi_prior_periods'), value: t(`payrollDetails.prior.${priorOf(details.gosi_prior_periods)}`) }] : []),
                ...(details.gosi_registered_basic !== null ? [wage('gosi_registered_basic'), wage('gosi_registered_housing'), wage('gosi_registered_commission')] : []),
                wage('gosi_registered_wage'),
                { label: t('payrollDetails.field.gosi_registered_wage_on'), value: details.gosi_registered_wage_on ? dates.civil(details.gosi_registered_wage_on) : null },
                ...reason,
              ]
        }
      />
      {today.gosi_registered === false ? (
        <InlineMessage tone="warning">{t('payrollDetails.insurance.noShare')}</InlineMessage>
      ) : isAssumed(details, saudi) ? (
        <InlineMessage tone="info">{t(today.gosi_registered == null ? 'payrollDetails.insurance.assumed' : 'payrollDetails.insurance.assumedLaw')}</InlineMessage>
      ) : null}
    </div>
  );
}

/** A sentence about a number on file; of a short one no digit is shown, so none is named (q1075-5). */
function useNumberWords() {
  const { t } = usePeopleTranslation();
  return (key: 'hint.keepNumber' | 'clearCard' | 'clearForeign' | 'clearGosi', masked: string) => {
    const last4 = lastFour(masked);
    return last4 ? t(`payrollDetails.${key}`, { last4 }) : t(`payrollDetails.${key}Short`);
  };
}

interface TextOptions {
  hint?: string;
  type?: string;
  ltr?: boolean;
  inputMode?: 'decimal' | 'numeric';
  max?: string;
}

function DetailsDialog({
  part,
  employeeId,
  saudi,
  details: shownDetails,
  onClose,
  onSaved,
}: {
  part: DetailsPart;
  employeeId: string;
  saudi: boolean;
  details: PayrollDetails;
  /** `outdated`: what is on file may be another than what the page shows. */
  onClose: (outdated: boolean) => void;
  /** `recalculates`: a fact the insurance shares follow was changed. */
  onSaved: (saved: PayrollDetails, recalculates: boolean) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  /** What was typed here was typed over this; after a lost answer that turns out to be saved, over what it left. */
  const [details, setDetails] = useState(shownDetails);
  const [values, setValues] = useState<DetailsValues>(() => detailsValues(details));
  /** What was sent and got no answer: nobody knows yet whether it was saved. */
  const [lost, setLost] = useState<DetailsValues | null>(null);
  const [errors, setErrors] = useState<DetailsErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** What happened to the save, where the failure alone does not say it. */
  const [refused, setRefused] = useState<'unread' | 'changed' | 'changedAfterLost' | 'busy' | 'unknown' | null>(null);
  /** The first days of later facts the server asks about; the choice stands in the form. */
  const [later, setLater] = useState<readonly string[]>([]);
  const destination = values.salary_destination;
  const shown = DESTINATION_FIELDS[destination];
  const money = useMoney();
  const dropped = droppedNumber(details, destination);
  // The sealed number of the chosen destination still on file (same destination as saved): keep it, or remove it.
  const sealedHere = destination === 'PAYROLL_CARD' ? 'payroll_card_number' : destination === 'FOREIGN_BANK_ACCOUNT' ? 'foreign_account' : null;
  const onFile = sealedHere && details.salary_destination === destination ? maskedNumber(details, sealedHere) : null;
  const parts = gosiParts(values);
  const anyPart = Boolean(values.gosi_registered_basic.trim() || values.gosi_registered_housing.trim() || values.gosi_registered_commission.trim());
  const wageHint = useId();
  const clearing = Boolean(onFile && sealedHere && values.clear_number && !values[sealedHere].trim());
  // A total from before the split goes on save when its date is emptied (u840-1).
  const legacyDropped = values.legacy_total !== null && !anyPart && !values.gosi_registered_wage_on.trim();

  function set(field: ValueField, value: string) {
    const dated = DATED_VALUES.includes(field);
    setValues((prev) => ({ ...prev, [field]: value, ...(dated ? { gosi_later_facts: null } : {}) }));
    if (dated) setLater([]);
    const at = dated ? 'gosi_applies_from' : errorFieldOf(field);
    if (errors[at] || errors[errorFieldOf(field)]) setErrors((prev) => ({ ...prev, [at]: undefined, [errorFieldOf(field)]: undefined }));
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setRefused(null);
    const found = validateDetails(values, details);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const now = await callApi(() => load(client, employeeId));
    if (!now.ok) {
      setSaving(false);
      setRefused(lost ? 'unknown' : 'unread');
      return false;
    }
    let opened = details;
    if (lost && isOnFile(lost, details, now.data, part)) {
      // The earlier try was saved after all: what was typed since then goes over it.
      setLost(null);
      if (lost === values) {
        setSaving(false);
        onSaved(now.data, changesShares(values, details));
        return false;
      }
      opened = now.data;
      setDetails(opened);
      const left = validateDetails(values, opened);
      if (Object.keys(left).length > 0) {
        setSaving(false);
        setErrors(left);
        return true;
      }
    }
    if (isOvertaken(values, opened, now.data, part)) {
      setSaving(false);
      setRefused(lost && opened === details ? 'changedAfterLost' : 'changed');
      return false;
    }
    const next = overFresh(values, opened, now.data);
    const outcome = await callApi(() => save(client, employeeId, toDetailsInput(next, now.data)));
    if (!outcome.ok && isUnsure(outcome.failure)) {
      const seen = await callApi(() => load(client, employeeId));
      setSaving(false);
      if (seen.ok && isOnFile(values, opened, seen.data, part)) {
        onSaved(seen.data, changesShares(next, now.data));
        return false;
      }
      setLost(values);
      setRefused('unknown');
      return false;
    }
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data, changesShares(next, now.data));
      return false;
    }
    if (outcome.failure.details.some(({ field, code }) => field === 'month' && code === 'PAYROLL_BUSY')) {
      setRefused('busy');
      return false;
    }
    const asked = laterFacts(outcome.failure.details);
    if (asked) {
      // What is there is kept unless he says otherwise.
      setLater(asked);
      setValues((prev) => ({ ...prev, gosi_later_facts: 'KEEP' }));
      return false;
    }
    const fieldErrors = detailsServerErrors(outcome.failure.details, part);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  const numberWords = useNumberWords();
  const withKeep = (hint: string) => (onFile ? `${hint} ${numberWords('hint.keepNumber', onFile)}` : hint);

  const text = (
    field: ValueField,
    { hint, type = 'text', ltr = true, inputMode, max }: TextOptions = {},
  ) => (
    <Field key={field} label={t(`payrollDetails.field.${field}`)} hint={hint} error={errors[errorFieldOf(field)] ? t(errors[errorFieldOf(field)]!) : undefined}>
      {(control) => (
        <Input
          {...control}
          name={field}
          type={type}
          dir={ltr ? 'ltr' : undefined}
          autoComplete="off"
          spellCheck={false}
          inputMode={inputMode}
          max={max}
          value={values[field] as string}
          onChange={(event) => set(field, event.target.value)}
        />
      )}
    </Field>
  );

  return (
    <FormDialog
      title={t(part === 'destination' ? 'payrollDetails.editTitle' : 'payrollDetails.insurance.title')}
      description={t(part === 'destination' ? 'payrollDetails.editAbout' : 'payrollDetails.insurance.editAbout')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      // After «changed» too: the next form opens over what is on file.
      onClose={() => onClose(lost !== null || details !== shownDetails || refused === 'changed')}
      onSubmit={submit}
    >
      {refused ? (
        <InlineMessage tone={refused === 'unknown' ? 'warning' : 'danger'} role="alert">
          {t(`payrollDetails.refused.${refused}`)}
        </InlineMessage>
      ) : null}
      {part === 'destination' ? (
        <>
          <Field
            label={t('payrollDetails.field.salary_destination')}
            hint={t(`payrollDetails.destinationHint.${destination}`)}
            error={errors.salary_destination ? t(errors.salary_destination) : undefined}
            required
          >
            {(control) => (
              <Select {...control} name="salary_destination" value={destination} onChange={(event) => set('salary_destination', event.target.value as SalaryDestination)}>
                {SALARY_DESTINATIONS.map((one) => (
                  <option key={one} value={one}>
                    {t(`payrollDetails.destination.${one}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          {dropped ? (
            <div data-drop={dropped}>
              <InlineMessage tone="warning">
                {t(dropped === 'payroll_card_number' ? 'payrollDetails.dropCard' : 'payrollDetails.dropForeign')}
              </InlineMessage>
            </div>
          ) : null}
          {destination === 'BANK_ACCOUNT_KSA' ? (
            <p className="text-sm text-muted-foreground">
              {t(details.has_iban ? 'payrollDetails.ibanKept' : 'payrollDetails.ibanMissing')} {t('payrollDetails.ibanWhere')}
            </p>
          ) : null}
          {shown.includes('payroll_card_number') ? text('payroll_card_number', { hint: withKeep(t('payrollDetails.hint.card')), inputMode: 'numeric' }) : null}
          {shown.includes('foreign_account') ? text('foreign_account', { hint: withKeep(t('payrollDetails.hint.foreignAccount')) }) : null}
          {onFile && sealedHere ? (
            <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="checkbox"
                name="clear_number"
                className="size-4 accent-primary"
                checked={clearing}
                disabled={Boolean(values[sealedHere].trim())}
                onChange={(event) => {
                  const checked = event.target.checked;
                  setValues((prev) => ({ ...prev, clear_number: checked }));
                }}
              />
              {numberWords(sealedHere === 'payroll_card_number' ? 'clearCard' : 'clearForeign', onFile)}
            </label>
          ) : null}
          {clearing ? <p className="text-sm text-muted-foreground">{t('payrollDetails.clearNumberEffect')}</p> : null}
          {shown.includes('foreign_bank_bic') ? text('foreign_bank_bic', { hint: t('payrollDetails.hint.bic') }) : null}
          {shown.includes('foreign_bank_name') ? text('foreign_bank_name', { hint: t('payrollDetails.hint.bankName'), ltr: false }) : null}
        </>
      ) : (
        <>
          <InsuranceFacts values={values} details={details} saudi={saudi} errors={errors} text={text} set={set} later={later} onLater={(choice) => setValues((prev) => ({ ...prev, gosi_later_facts: choice }))} onClear={(clear) => setValues((prev) => ({ ...prev, clear_gosi_number: clear }))} />
          <fieldset className="flex flex-col gap-4" aria-describedby={wageHint}>
            <legend className="mb-1 text-sm font-medium">{t('payrollDetails.gosiWage')}</legend>
            <p id={wageHint} className="text-sm text-muted-foreground">
              {t('payrollDetails.hint.wage')}
            </p>
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
              {text('gosi_registered_basic', { inputMode: 'decimal' })}
              {text('gosi_registered_housing', { inputMode: 'decimal' })}
              {text('gosi_registered_commission', { hint: t('payrollDetails.hint.commission'), inputMode: 'decimal' })}
            </div>
            <p className="text-sm" aria-live="polite" data-gosi-total>
              {parts.total !== null ? t('payrollDetails.total', { total: money(parts.total) }) : null}
            </p>
          </fieldset>
          {values.legacy_total !== null && !anyPart ? (
            legacyDropped ? (
              <div data-legacy-drop>
                <InlineMessage tone="warning">{t('payrollDetails.legacyDrop', { total: money(values.legacy_total) })}</InlineMessage>
              </div>
            ) : (
              <InlineMessage tone="info">{t('payrollDetails.legacyTotal', { total: money(values.legacy_total) })}</InlineMessage>
            )
          ) : null}
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">{text('gosi_registered_wage_on', { type: 'date' })}</div>
        </>
      )}
    </FormDialog>
  );
}

/** What he is at the social insurance. The reason is asked for once something of it changes. */
function InsuranceFacts({
  values,
  details,
  saudi,
  errors,
  text,
  set,
  later,
  onLater,
  onClear,
}: {
  values: DetailsValues;
  details: PayrollDetails;
  saudi: boolean;
  errors: DetailsErrors;
  text: (field: ValueField, options?: TextOptions) => ReactNode;
  set: (field: ValueField, value: string) => void;
  later: readonly string[];
  onLater: (choice: NonNullable<DetailsValues['gosi_later_facts']>) => void;
  onClear: (clear: boolean) => void;
}) {
  const { t } = usePeopleTranslation();
  const words = useDatedWords();
  const numberWords = useNumberWords();
  const onFile = details.gosi_number_masked;
  const registered = values.gosi_registered;
  const choice = <Value extends string>(field: 'gosi_registered' | 'gosi_case' | 'gosi_prior_periods', options: ReadonlyArray<readonly [Value, string]>, hint: string) => (
    <Field label={t(`payrollDetails.field.${field}`)} hint={hint} error={errors[field] ? t(errors[field]!) : undefined}>
      {(control) => (
        <Select {...control} name={field} value={values[field]} onChange={(event) => set(field, event.target.value)}>
          {options.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
  return (
    <>
      {choice('gosi_registered', REGISTERED.map((one) => [one, t(`payrollDetails.registered.${one}`)] as const), t(`payrollDetails.registeredHint.${registered}`))}
      {registered === 'YES' ? (
        <>
          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            {text('gosi_number', { hint: onFile ? numberWords('hint.keepNumber', onFile) : t('payrollDetails.hint.gosiNumber'), inputMode: 'numeric' })}
            {text('gosi_registered_on', { type: 'date', max: todayCivilDate(), hint: t('payrollDetails.hint.registeredOn') })}
          </div>
          {onFile ? (
            <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input
                type="checkbox"
                name="clear_gosi_number"
                className="size-4 accent-primary"
                checked={values.clear_gosi_number && !values.gosi_number.trim()}
                disabled={Boolean(values.gosi_number.trim())}
                onChange={(event) => onClear(event.target.checked)}
              />
              {numberWords('clearGosi', onFile)}
            </label>
          ) : null}
        </>
      ) : details.gosi_number_masked || details.gosi_registered_on ? (
        <p className="text-sm text-muted-foreground">{t('payrollDetails.insurance.kept')}</p>
      ) : null}
      {asksCase(values, details, saudi) ? choice('gosi_case', [['', t('payrollDetails.case.UNKNOWN')] as const, ...GOSI_CASES.map((one) => [one, t(`payrollDetails.case.${one}`)] as const)], t(`payrollDetails.caseHint.${values.gosi_case === 'PENSIONER' ? 'PENSIONER' : 'other'}`)) : null}
      {asksFrom(values, details) ? (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <Field
            label={t('payrollDetails.field.gosi_applies_from')}
            hint={t(`payrollDetails.from.hint.${fromHint(values, details)}`)}
            error={errors.gosi_applies_from && values.gosi_from !== 'MONTH' ? t(errors.gosi_applies_from) : undefined}
          >
            {(control) => (
              <Select {...control} name="gosi_from" value={values.gosi_from} onChange={(event) => set('gosi_from', event.target.value)}>
                {/* Nothing is chosen for him: from the beginning reaches every month that is not locked. */}
                <option value="RECORDED">{changesFacts(values, details) ? t('payrollDetails.from.choose') : t('payrollDetails.from.RECORDED', { from: words.from(details.gosi_applies_from ?? null) })}</option>
                <option value="BEGINNING">{t('payrollDetails.from.BEGINNING')}</option>
                <option value="MONTH">{t('payrollDetails.from.MONTH')}</option>
              </Select>
            )}
          </Field>
          {values.gosi_from === 'MONTH' ? text('gosi_from_month', { type: 'month' }) : null}
        </div>
      ) : null}
      {later.length > 0 ? <LaterFacts days={later} timeline={timelineOf(details)} value={values.gosi_later_facts} onChange={onLater} /> : null}
      {saudi ? choice('gosi_prior_periods', (['DERIVE', 'YES', 'NO'] as const).map((one) => [one, t(`payrollDetails.prior.${one}`)] as const), t('payrollDetails.hint.prior')) : null}
      {needsReason(values, details) ? (
        <>
          <ReasonField
            label={t('payrollDetails.field.gosi_change_reason')}
            hint={t('payrollDetails.hint.reason')}
            error={errors.gosi_change_reason ? t(errors.gosi_change_reason) : undefined}
            value={values.gosi_change_reason}
            maxLength={500}
            onChange={(value) => set('gosi_change_reason', value)}
          />
          {changesShares(values, details) ? <InlineMessage tone="info">{t('payrollDetails.insurance.effect')}</InlineMessage> : null}
        </>
      ) : null}
    </>
  );
}

/** The server found facts that begin later and asks what becomes of them: nothing is stored until this is answered. */
function LaterFacts({ days, timeline, value, onChange }: { days: readonly string[]; timeline: readonly DatedFacts[]; value: DetailsValues['gosi_later_facts']; onChange: (choice: NonNullable<DetailsValues['gosi_later_facts']>) => void }) {
  const { t } = usePeopleTranslation();
  const words = useDatedWords();
  const id = useId();
  return (
    <div role="alert">
      <InlineMessage tone="warning">
        <fieldset aria-describedby={id} className="flex flex-col gap-2">
          <legend className="font-medium">{t('payrollDetails.later.title')}</legend>
          <ul id={id} className="list-disc ps-5">
            {days.map((day) => {
              const one = timeline.find(({ applies_from }) => applies_from === day);
              return (
                <li key={day}>
                  {words.from(day)}
                  {one ? `: ${words.facts(one)}` : null}
                </li>
              );
            })}
          </ul>
          {(['KEEP', 'DROP'] as const).map((choice) => (
            <label key={choice} className="flex min-h-(--control-height) items-center gap-2 max-md:min-h-11">
              <input type="radio" name="gosi_later_facts" className="size-4 accent-primary" checked={value === choice} onChange={() => onChange(choice)} />
              {t(`payrollDetails.later.${choice}`, { month: words.month(days[0]!) })}
            </label>
          ))}
          <p>{t('payrollDetails.later.again')}</p>
        </fieldset>
      </InlineMessage>
    </div>
  );
}
