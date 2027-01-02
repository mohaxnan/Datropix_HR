import { CircleCheckIcon, DownloadIcon, LockOpenIcon, UsersRoundIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { saveBlob } from '@/modules/letters/lettersModel';
import { textareaClasses } from '../scheduleUi';
import { useMonthLabel } from '../timeUi';
import type { UnitOption } from './ItemsSection';
import { isPaySent, reopenProblem } from './confirmModel';
import { sheetApi } from './sheetApi';
import { REASON_MAX } from './sheetModel';
import type { SheetEvent } from './sheetTypes';
import { SECTION, useSheet, useSheetAccess, useSheetText } from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

/** A confirmed sheet: by whom and when, that it is read only, and the way to open it again or why there is none. */
export function ConfirmedNote() {
  const { t } = useSheetTranslation();
  const { sheet, goTo } = useSheet();
  const { manages, confirms } = useSheetAccess();
  const dates = useDateFormatters();
  const text = useSheetText();
  const [reopening, setReopening] = useState(false);
  const date = sheet.confirmed_at ? dates.instant(sheet.confirmed_at) : '';
  const n = sheet.version_no ?? 1;
  const sent = isPaySent(sheet.pay_run_state) ? sheet.pay_run_state : null;
  const since = sheet.differences.since_confirmed;
  return (
    <>
      <InlineMessage tone="success">
        <div className="flex flex-col items-start gap-2">
          <p className="font-semibold">
            {sheet.confirmed_by ? t('confirmed.by', { name: text.name(sheet.confirmed_by), date, n }) : t('confirmed.at', { date, n })}
          </p>
          {sheet.left_out ? <p>{t('confirmed.leftOut')}</p> : sheet.without_effect ? <p>{t('confirmed.withoutEffect')}</p> : null}
          <p>{t('confirmed.readOnly')}</p>
          {sent && (confirms || manages) ? <p>{t(`reopen.why.${sent}`)}</p> : null}
          {!sent && !confirms && manages ? <p>{t('reopen.why.noRight')}</p> : null}
          {!sent && confirms ? (
            <Button type="button" size="sm" variant="outline" className="text-foreground max-sm:h-11" onClick={() => setReopening(true)}>
              <LockOpenIcon aria-hidden="true" />
              {t('reopen.button')}
            </Button>
          ) : null}
        </div>
      </InlineMessage>
      {since > 0 ? (
        <InlineMessage tone="warning">
          <div className="flex flex-wrap items-center gap-3">
            <p className="min-w-0 grow">
              {t('confirmed.since', { count: since })}
              {manages ? ` ${t(sent || !confirms ? 'confirmed.sinceClosed' : 'confirmed.sinceOpen')}` : null}
            </p>
            <Button type="button" size="sm" variant="outline" className="text-foreground max-sm:h-11" onClick={() => goTo(SECTION.differences)}>
              {t('confirmed.show')}
            </Button>
          </div>
        </InlineMessage>
      ) : null}
      {reopening ? <ReopenDialog onClose={() => setReopening(false)} /> : null}
    </>
  );
}

const REOPEN_REFUSALS = ['NOT_CONFIRMED', 'PAYROLL_SENT', 'DIFFERENCE_SETTLED', 'IN_SETTLEMENT', 'PAYROLL_BUSY', 'OUT_OF_REACH'] as const;

/** «إعادة فتح الكشف» with its reason. A refusal stays in the dialog and says what is possible instead. */
function ReopenDialog({ onClose }: { onClose: () => void }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheet, sheetKey, say, changed } = useSheet();
  const monthLabel = useMonthLabel();
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const month = monthLabel(sheetKey.month);
  const code = REOPEN_REFUSALS.find((known) => known === failure?.details[0]?.code);

  async function submit(): Promise<boolean> {
    const problem = reopenProblem(reason, REASON_MAX);
    setError(problem);
    setFailure(null);
    if (problem) return true;
    setSaving(true);
    const outcome = await callApi(() => sheetApi.reopen(client, sheetKey, reason.trim()));
    setSaving(false);
    if (outcome.ok) {
      say({ tone: 'success', text: t('reopen.done', { month }) });
      onClose();
      changed('reopen');
    } else setFailure(outcome.failure);
    return false;
  }

  const waiting = sheet.differences.since_confirmed;
  return (
    <FormDialog
      title={t('reopen.title', { month })}
      description={t('reopen.body')}
      saving={saving}
      failure={code ? null : failure}
      hasErrors={error !== null}
      onClose={() => {
        onClose();
        // What the refusal told is true of the page behind as well.
        if (code) changed('reopen');
      }}
      onSubmit={submit}
      submitLabel={t('reopen.button')}
    >
      {code ? (
        <InlineMessage tone="danger" role="alert">
          {t(`reopen.refused.${code}`)}
        </InlineMessage>
      ) : null}
      {sheet.pay_run_state === 'CALCULATED' ? <InlineMessage tone="warning">{t(sheet.policy.attendance_source === 'CONFIRMED_SHEET' ? 'reopen.CALCULATED' : 'reopen.apart')}</InlineMessage> : null}
      {waiting > 0 ? <InlineMessage tone="info">{t('reopen.waiting', { count: waiting })}</InlineMessage> : null}
      <Field label={t('reopen.reason')} required hint={t('reopen.reasonHint')} error={error ? t(error as 'reopen.reasonLength') : undefined}>
        {(control) => (
          <textarea
            {...control}
            name="reason"
            rows={3}
            maxLength={REASON_MAX}
            className={textareaClasses}
            value={reason}
            onChange={(event) => setReason(event.target.value)}
          />
        )}
      </Field>
      <p className="text-xs text-muted-foreground">{t(`pay.note.${sheet.policy.attendance_source}`)}</p>
    </FormDialog>
  );
}

/** PDF and Excel of the sheet, whole or of one department. */
export function SheetFiles({ units }: { units: readonly UnitOption[] }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheet, sheetKey } = useSheet();
  const [unit, setUnit] = useState('');
  const [busy, setBusy] = useState<'pdf' | 'xlsx' | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function download(kind: 'pdf' | 'xlsx') {
    setBusy(kind);
    setFailure(null);
    const outcome = await callApi(() => sheetApi[kind](client, sheetKey, { org_unit_id: unit || undefined }));
    setBusy(null);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    const draft = sheet.status === 'OPEN' ? '-draft' : '';
    saveBlob(`attendance-sheet-${sheetKey.month}${draft}.${kind}`, outcome.data as unknown as Blob);
  }

  const tooLong = failure?.details[0]?.code === 'TOO_MANY_ROWS';
  return (
    <section aria-labelledby="sheet-files" className="flex flex-col gap-3 border-t border-border pt-4">
      <h2 id="sheet-files" className="text-base font-semibold">
        {t('files.title')}
      </h2>
      <div className="flex flex-wrap items-end gap-3">
        {units.length > 0 ? (
          <Field label={t('files.unit')} className="w-full sm:w-56">
            {(control) => (
              <Select {...control} value={unit} onChange={(event) => setUnit(event.target.value)}>
                <option value="">{t('filter.allUnits')}</option>
                {units.map((option) => (
                  <option key={option.id} value={option.id}>
                    {option.name}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
        {(['pdf', 'xlsx'] as const).map((kind) => (
          <Button
            key={kind}
            type="button"
            variant="outline"
            disabled={busy !== null}
            aria-busy={busy === kind || undefined}
            onClick={() => void download(kind)}
          >
            <DownloadIcon aria-hidden="true" />
            {t(busy === kind ? 'files.busy' : `files.${kind}`)}
          </Button>
        ))}
      </div>
      {tooLong ? (
        <InlineMessage tone="danger" role="alert">
          {t('files.TOO_MANY_ROWS')}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}
      <p className="text-xs text-muted-foreground">
        {t('files.hint')}
        {sheet.status === 'OPEN' ? ` ${t('files.draft')}` : null}
      </p>
    </section>
  );
}

const EVENT_ICON = { CONFIRMED: CircleCheckIcon, REOPENED: LockOpenIcon, TEAM_REVIEWED: UsersRoundIcon } as const;

/** Every confirmation, reopening and team review, in the server's order. */
export function SheetHistory() {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheet, sheetKey } = useSheet();
  const { entity, group, month } = sheetKey;
  const reviewed = sheet.team_reviews.map((review) => review.reviewed_at).join('|');
  const { state, reload } = useApiLoad(
    () => sheetApi.history(client, { entity, group, month }),
    [client, entity, group, month, sheet.status, sheet.version_no, sheet.confirmed_at, reviewed],
  );
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  const { items } = state.data;
  if (items.length === 0) return <p className="text-sm text-muted-foreground">{t('history.empty')}</p>;
  return (
    <>
      <ol aria-label={t('group.history')} className="rounded-card border border-border bg-card">
        {items.map((event, index) => (
          <HistoryRow key={`${event.kind}|${event.at}|${index}`} event={event} />
        ))}
      </ol>
      <p className="mt-2 text-xs text-muted-foreground">{t('history.numbers')}</p>
    </>
  );
}

function HistoryRow({ event }: { event: SheetEvent }) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  const dates = useDateFormatters();
  const Icon = EVENT_ICON[event.kind] ?? CircleCheckIcon;
  const date = dates.instant(event.at);
  return (
    <li className="flex items-start gap-3 border-t border-border px-4 py-3 text-sm first:border-t-0">
      <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <div className="flex min-w-0 flex-col gap-0.5">
        <p className="font-medium">
          {t(`history.${event.kind}`, { n: event.version_no ?? '' })}
          {event.left_out ? ` · ${t('history.leftOut')}` : event.without_effect ? ` · ${t('history.withoutEffect')}` : null}
        </p>
        <p className="text-xs text-muted-foreground">
          {event.actor ? t('history.by', { name: text.name(event.actor), date }) : t('history.at', { date })}
          {event.kind === 'CONFIRMED' && event.closed_through ? ` · ${t('history.through', { date: dates.civil(event.closed_through) })}` : null}
        </p>
        {event.reason ? <p className="break-words text-xs text-muted-foreground">{t('row.reason', { reason: event.reason })}</p> : null}
      </div>
    </li>
  );
}
