import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { shortRef } from '@/modules/approvals/approvalsForms';
import { FormDialog, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { dayWords, formatDaysX100 } from './leaveModel';
import { leaveApi } from './leaveApi';
import { LAW_VALUES, failureRefusalKey, lowersBalance, lowersRate, refusalKey, termsText } from './leaveEntitlementsModel';
import type { EntitlementTerms, LeaveEntitlementRecalculation, LeaveEntitlementRecalculationInput } from './leaveTypes';
import { leaveTdClasses, leaveThClasses } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';

type Scope = 'all' | 'one';

/**
 * «إعادة احتساب الاستحقاق» (T-0252 S1): choose everyone or one employee and the start day, see the change per employee
 * (terms and available balance before and after, a drop marked), who is refused and why, then confirm. Nothing is
 * written before the confirmation; the confirmation computes again and its own answer is what is told.
 */
export function RecalculationDialog({
  employee,
  onClose,
  onWritten,
}: {
  /** One employee fixed (from his file); absent = the company page, where everyone or one is chosen. */
  employee?: { id: string; name: string };
  onClose: () => void;
  onWritten: (notice: string) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const [scope, setScope] = useState<Scope>(employee ? 'one' : 'all');
  const [chosen, setChosen] = useState(employee?.id ?? '');
  const [from, setFrom] = useState(today);
  const [preview, setPreview] = useState<LeaveEntitlementRecalculation | null>(null);
  const [fieldErrors, setFieldErrors] = useState<{ employee?: string; from?: string }>({});
  const [refusal, setRefusal] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  const nameOf = (id: string) => (employee && id === employee.id ? employee.name : directory.name(id) || shortRef(id));
  const body = (): LeaveEntitlementRecalculationInput => ({ employee_id: scope === 'one' ? chosen : null, effective_from: from });

  function failed(outcome: ApiFailure) {
    const key = failureRefusalKey(outcome);
    setRefusal(key ? t(key, LAW_VALUES) : null);
    setFailure(key ? null : outcome);
  }

  async function submit(): Promise<boolean> {
    setRefusal(null);
    setFailure(null);
    if (!preview) {
      const errors = {
        ...(scope === 'one' && !chosen ? { employee: t('form.required') } : {}),
        ...(!from ? { from: t('form.required') } : {}),
      };
      setFieldErrors(errors);
      if (Object.keys(errors).length > 0) return true;
      setSaving(true);
      const outcome = await callApi(() => leaveApi.previewRecalculation(client, body()));
      setSaving(false);
      if (outcome.ok) setPreview(outcome.data);
      else failed(outcome.failure);
      return false;
    }
    setSaving(true);
    const outcome = await callApi(() => leaveApi.recalculate(client, body()));
    setSaving(false);
    if (!outcome.ok) {
      failed(outcome.failure);
      return false;
    }
    const written = outcome.data;
    const differs = written.changes.length !== preview.changes.length || written.refused.length !== preview.refused.length;
    const text = t('ent.recalc.written', { count: written.changes.length, date: dates.civil(written.effective_from) });
    onWritten(differs ? `${text} ${t('ent.recalc.differs', { count: written.refused.length })}` : text);
    return false;
  }

  const nothing = preview !== null && preview.changes.length === 0;

  return (
    <FormDialog
      title={employee ? t('ent.recalc.titleOne', { name: employee.name }) : t('ent.recalc.title')}
      description={preview ? t('ent.recalc.previewDescription') : t('ent.recalc.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(fieldErrors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={preview ? t('ent.recalc.confirm', { count: preview.changes.length }) : t('ent.recalc.preview')}
      savingLabel={preview ? t('ent.recalc.writing') : t('ent.recalc.previewing')}
      dismissLabel={nothing ? t('common.close') : undefined}
      hideSubmit={nothing}
      wide
      stickyActions
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal}
        </InlineMessage>
      ) : null}
      {preview ? (
        <PreviewBody preview={preview} nameOf={nameOf} onBack={() => setPreview(null)} />
      ) : (
        <>
          {employee ? null : (
            <fieldset className="flex flex-col gap-1">
              <legend className="mb-1 text-sm font-medium">{t('ent.recalc.scope')}</legend>
              {(['all', 'one'] as const).map((value) => (
                <label key={value} className="flex min-h-(--control-height) items-center gap-2 text-sm">
                  <input
                    type="radio"
                    name="recalc_scope"
                    className="size-4 accent-primary"
                    checked={scope === value}
                    onChange={() => {
                      setScope(value);
                      setFieldErrors({});
                    }}
                  />
                  {value === 'all' ? t('ent.recalc.scopeAll') : t('ent.recalc.scopeOne')}
                </label>
              ))}
            </fieldset>
          )}
          {!employee && scope === 'one' ? (
            <Field label={t('ent.recalc.employee')} required error={fieldErrors.employee}>
              {(control) => (
                <EmployeeSelect
                  control={control}
                  employees={directory.list}
                  value={chosen}
                  onChange={(id) => {
                    setChosen(id);
                    setFieldErrors((prev) => ({ ...prev, employee: undefined }));
                  }}
                  placeholder={t('ent.recalc.chooseEmployee')}
                />
              )}
            </Field>
          ) : null}
          <Field
            className="max-w-60"
            label={t('ent.recalc.from')}
            required
            hint={from ? `${dates.civil(from)} · ${t('ent.recalc.fromHint')}` : t('ent.recalc.fromHint')}
            error={fieldErrors.from}
          >
            {(control) => <Input {...control} name="effective_from" type="date" dir="ltr" value={from} onChange={(event) => setFrom(event.target.value)} />}
          </Field>
        </>
      )}
    </FormDialog>
  );
}

function PreviewBody({ preview, nameOf, onBack }: { preview: LeaveEntitlementRecalculation; nameOf: (id: string) => string; onBack: () => void }) {
  const { t } = useLeaveTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const terms = (value: EntitlementTerms | null) => {
    if (!value) return t('ent.byType');
    const text = termsText(value);
    return t(text.key, text.values);
  };
  const days = (x100: number) => t('common.days', { ...dayWords(formatDaysX100(x100)) });
  const drops = preview.changes.filter(lowersBalance).length;
  const summaryRef = useRef<HTMLParagraphElement>(null);
  // The submit button now confirms: the focus moves to the preview, so a second press does not save it unread (u659-3).
  useEffect(() => {
    summaryRef.current?.focus();
  }, []);

  return (
    <div className="flex flex-col gap-4">
      <p ref={summaryRef} tabIndex={-1} className="text-sm outline-none" role="status">
        {t('ent.recalc.summary', {
          changes: preview.changes.length,
          refused: preview.refused.length,
          unchanged: preview.unchanged_count,
          date: dates.civil(preview.effective_from),
          asOf: dates.civil(preview.as_of),
        })}
      </p>
      {drops > 0 ? <InlineMessage tone="warning">{t('ent.recalc.drops', { count: drops })}</InlineMessage> : null}
      {preview.changes.length === 0 ? (
        <InlineMessage tone="info">{t('ent.recalc.nothing')}</InlineMessage>
      ) : (
        <TableRegion label={t('ent.recalc.changesCaption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('ent.recalc.changesCaption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={leaveThClasses}>{t('ent.recalc.col.employee')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.recalc.col.before')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.recalc.col.after')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.recalc.col.availableBefore')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.recalc.col.availableAfter')}</th>
              </tr>
            </thead>
            <tbody>
              {preview.changes.map((change) => {
                const drop = lowersBalance(change);
                return (
                  <tr key={change.employee_id} className="border-t border-border">
                    <th scope="row" className={leaveThClasses}>
                      {nameOf(change.employee_id)}
                      <span className="block text-xs font-normal text-muted-foreground">{t('ent.recalc.fromDate', { date: dates.civil(change.effective_from) })}</span>
                    </th>
                    <td className={leaveTdClasses}>{terms(change.before)}</td>
                    <td className={leaveTdClasses}>
                      <span className="font-medium">{pick(change.name_ar, change.name_en)}</span>
                      <span className="block">{terms(change.after)}</span>
                      {lowersRate(change) ? <span className="block text-xs font-medium text-warning-fg">{t('ent.recalc.rateDrop')}</span> : null}
                    </td>
                    <td className={leaveTdClasses}>
                      <bdi>{days(change.available_before_x100)}</bdi>
                    </td>
                    <td className={leaveTdClasses}>
                      <bdi>{days(change.available_after_x100)}</bdi>
                      {drop ? <span className="block text-xs font-medium text-warning-fg">{t('ent.recalc.balanceDrop')}</span> : null}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
      {preview.refused.length > 0 ? (
        <section aria-labelledby="recalc-refused" className="flex flex-col gap-2">
          <h3 id="recalc-refused" className="text-sm font-semibold">
            {t('ent.recalc.refusedTitle', { count: preview.refused.length })}
          </h3>
          <ul className="flex flex-col gap-1 text-sm">
            {preview.refused.map((refused) => (
              <li key={refused.employee_id} className="rounded-input border border-danger-border bg-danger-bg px-3 py-2 text-danger-fg">
                <span className="font-medium">{nameOf(refused.employee_id)}</span>
                {' — '}
                {t(refusalKey(refused.code, 'employee_id') ?? 'ent.refusal.other', LAW_VALUES)}
              </li>
            ))}
          </ul>
          <p className="text-xs text-muted-foreground">{t('ent.recalc.refusedHelp')}</p>
        </section>
      ) : null}
      <Button type="button" variant="outline" className="self-start" onClick={onBack}>
        {t('ent.recalc.back')}
      </Button>
    </div>
  );
}
