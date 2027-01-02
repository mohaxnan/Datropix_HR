import type { Schemas } from '@datropix/api-client';
import { CalendarDaysIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { Link } from '@/app/router';
import { MonthDayPicker, monthDayWords } from '@/components/common/MonthDayPicker';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice } from '@/modules/approvals/approvalsUi';
import {
  type YearChoice,
  type YearFormValues,
  sameYear,
  toBalanceYearInput,
  yearFormError,
  yearFormOf,
  yearInUse,
  yearLastDay,
  yearRefusalKey,
} from './balanceYearModel';
import type { EntitlementEmployee } from './EmployeeEntitlementPanel';
import { leaveApi } from './leaveApi';
import { type YearEndRuleSetting, yearEndRuleOf } from './balanceBreakdownModel';
import type { BalanceYear, EmployeeBalanceYear } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';
import { YearEndLines, yearEndRuleWords } from './YearEndLines';

const CHOICES: readonly YearChoice[] = ['COMPANY', 'JOINING_DATE', 'CALENDAR', 'CUSTOM'];
type CompanySettings = Schemas['CompanySettingsResponse'];
const NO_SETTINGS: CompanySettings = { settings: [] };
/** The settings row of the year-end rule (section «الإجازات»). */
const YEAR_END_SETTING_HREF = '/admin/settings/leave?focus=leave.annual_year_end';

/** "From the hire date" / "Calendar year" / "From 1 July each year". */
function useYearWords() {
  const { t } = useLeaveTranslation();
  return (year: BalanceYear) =>
    year.kind === 'CUSTOM' ? t('year.kind.CUSTOM', { date: monthDayWords(t, year) }) : t(`year.kind.${year.kind}`);
}

/**
 * The leave year part of the employee file (T-0252 S3): the year the employee is in (the company's or the employee's
 * own), when the next one starts, and the year ends the daily job wrote (held, carried, lapsed, and the rule). HR with
 * `leave.type.manage` sets the employee's own year or the company's again; never on one's own file (OWN_BALANCE_YEAR),
 * and not on a file that is not in active service (said in a line, u675-4). A written year end is corrected from its
 * row, also after the service ended: the balance is still paid then.
 * Lines of a private type outside the reader's circle never arrive (the server leaves them out).
 */
export function EmployeeBalanceYearPanel({
  employee,
  onBalanceChanged,
}: {
  employee: EntitlementEmployee;
  /** A new balance year or a corrected year end: the balance shown elsewhere on the page is no longer true. */
  onBalanceChanged?: () => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const yearWords = useYearWords();
  const { state, reload, setData } = useApiLoad(() => leaveApi.balanceYear(client, employee.id), [client, employee.id]);
  const [editing, setEditing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.leaveManage);
  const mayChange = canManage && !employee.self && employee.active;

  const heading = (
    <h2 id="employee-balance-year" className="text-lg font-semibold">
      {t('year.title')}
    </h2>
  );
  if (state.status === 'loading') {
    return (
      <section aria-labelledby="employee-balance-year" className="flex flex-col gap-4">
        {heading}
        <LoadingState lines={3} />
      </section>
    );
  }
  if (state.status === 'failed') {
    const failure = state.failure;
    return (
      <section aria-labelledby="employee-balance-year" className="flex flex-col gap-4">
        {heading}
        {failure.kind === 'denied' ? (
          <InlineMessage tone="info">{t('year.denied')}</InlineMessage>
        ) : failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={CalendarDaysIcon} title={t('year.notAvailableTitle')} description={t('year.notAvailable')} />
        ) : (
          <ApiFailureState failure={failure} onRetry={reload} />
        )}
      </section>
    );
  }
  const view = state.data;

  return (
    <section aria-labelledby="employee-balance-year" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          {heading}
          <p className="text-sm text-muted-foreground">
            {view.own ? t('year.own', { rule: yearWords(view.own) }) : t('year.company', { rule: yearWords(view.company) })}
          </p>
        </div>
        {mayChange ? (
          <Button type="button" variant="outline" onClick={() => setEditing(true)}>
            <CalendarDaysIcon aria-hidden="true" />
            {t('year.edit')}
          </Button>
        ) : null}
      </div>
      {canManage && employee.self ? <InlineMessage tone="info">{t('year.refusal.OWN_BALANCE_YEAR')}</InlineMessage> : null}
      {canManage && !employee.self && !employee.active ? <InlineMessage tone="info">{t('year.inactive')}</InlineMessage> : null}
      <Notice text={notice} />
      <div className="rounded-card border border-border p-4 text-sm">
        <p className="font-medium">{t('year.current', { from: dates.civil(view.year_start), to: dates.civil(yearLastDay(view)) })}</p>
        <YearEndRuleLine nextYearStart={view.next_year_start} />
      </div>
      <YearEndLines
        employee={employee}
        lines={view.lines}
        mayCorrect={canManage && !employee.self}
        onCorrected={(saved, text) => {
          setData(saved);
          setNotice(text);
          onBalanceChanged?.();
        }}
      />
      {editing ? (
        <BalanceYearDialog
          employee={employee}
          view={view}
          onClose={() => setEditing(false)}
          onSaved={(saved) => {
            setEditing(false);
            setData(saved);
            setNotice(t('year.saved', { rule: yearWords(yearInUse(saved)) }));
            onBalanceChanged?.();
          }}
        />
      ) : null}
    </section>
  );
}

/**
 * May the reader read the leave settings: the platform's read right, or the right that changes this section
 * (`leave.type.manage`), as the server and the settings page decide it (u683-6).
 */
function useMayReadLeaveSettings(): boolean {
  const permissions = usePermissions();
  return permissions.can(PERMISSION.settingsRead) || permissions.can(PERMISSION.leaveManage);
}

/** The company's year-end rule, read from the settings when the reader may read them (else null: the line stays general). */
function useYearEndRule(): YearEndRuleSetting | null {
  const client = useApiClient();
  const mayRead = useMayReadLeaveSettings();
  const { state } = useApiLoad<CompanySettings>(
    () => (mayRead ? client.GET('/v1/tenancy/settings') : Promise.resolve({ data: NO_SETTINGS, response: new Response() })),
    [client, mayRead],
  );
  if (state.status !== 'ready') return null;
  return yearEndRuleOf(state.data.settings);
}

/**
 * When the next year starts and which year-end rule applies to the balance then (u675-3): named from the settings when
 * the reader may read them, with a link to it there; otherwise a general sentence. The link says "change" only to
 * a reader who may change it (u683-6).
 */
function YearEndRuleLine({ nextYearStart }: { nextYearStart: string }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const mayRead = useMayReadLeaveSettings();
  const mayChange = usePermissions().can(PERMISSION.leaveManage);
  const setting = useYearEndRule();
  const date = dates.civil(nextYearStart);
  return (
    <>
      <p className="text-muted-foreground">
        {setting ? t('year.nextRule', { date, rule: yearEndRuleWords(t, setting.rule, setting.capDays) }) : t('year.next', { date })}
      </p>
      {mayRead ? (
        <Link href={YEAR_END_SETTING_HREF} className="mt-1 inline-flex min-h-11 items-center font-medium text-primary underline-offset-4 hover:underline sm:min-h-0">
          {t(mayChange ? 'year.ruleLink' : 'year.ruleLinkRead')}
        </Link>
      ) : null}
    </>
  );
}

/** Set the employee's own leave year, or the company's again. Written year ends stay; the new year counts after the last. */
function BalanceYearDialog({
  employee,
  view,
  onClose,
  onSaved,
}: {
  employee: EntitlementEmployee;
  view: EmployeeBalanceYear;
  onClose: () => void;
  onSaved: (saved: EmployeeBalanceYear) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const yearWords = useYearWords();
  const id = useId();
  const [values, setValues] = useState<YearFormValues>(() => yearFormOf(view));
  const [refusal, setRefusal] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    setRefusal(null);
    setFailure(null);
    const problem = yearFormError(values);
    if (problem) {
      setRefusal(problem);
      return false;
    }
    if (sameYear(view, values)) {
      onClose();
      return false;
    }
    setSaving(true);
    const outcome = await callApi(() => leaveApi.setBalanceYear(client, employee.id, toBalanceYearInput(values)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const key = yearRefusalKey(outcome.failure);
    setRefusal(key);
    setFailure(key ? null : outcome.failure);
    return false;
  }

  const label = (choice: YearChoice) =>
    choice === 'COMPANY' ? t('year.form.COMPANY', { rule: yearWords(view.company) }) : t(`year.form.${choice}`);

  return (
    <FormDialog
      title={t('year.form.title', { name: employee.name })}
      description={t('year.form.description')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('year.form.submit')}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {t(refusal)}
        </InlineMessage>
      ) : null}
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t('year.form.legend')}</legend>
        {CHOICES.map((choice) => (
          <label key={choice} className="inline-flex min-h-(--control-height) items-center gap-2 text-sm">
            <input
              type="radio"
              name={`${id}-year`}
              value={choice}
              checked={values.choice === choice}
              disabled={saving}
              onChange={() => {
                setValues((prev) => ({ ...prev, choice }));
                setRefusal(null);
              }}
              className="size-4 accent-primary"
            />
            {label(choice)}
          </label>
        ))}
      </fieldset>
      {values.choice === 'CUSTOM' ? (
        <fieldset className="flex flex-col gap-2">
          <legend className="mb-1 text-sm font-medium">{t('year.form.start')}</legend>
          <MonthDayPicker
            value={values.start}
            disabled={saving}
            name="balance-year-start"
            onChange={(start) => {
              setValues((prev) => ({ ...prev, start }));
              setRefusal(null);
            }}
          />
        </fieldset>
      ) : null}
    </FormDialog>
  );
}
