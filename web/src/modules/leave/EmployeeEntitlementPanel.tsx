import { CalculatorIcon, ScaleIcon, UserCheckIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { type Errors } from './leaveModel';
import { leaveApi } from './leaveApi';
import { type AssignValues, LAW_VALUES, failureRefusalKey, refusalKey, surelyBelowLaw, termsText, validateAssign } from './leaveEntitlementsModel';
import type { EmployeeEntitlementList, LeaveEntitlement } from './leaveTypes';
import { leaveTdClasses, leaveThClasses } from './leaveUi';
import { RecalculationDialog } from './EntitlementRecalculation';
import { useLeaveTranslation } from './useLeaveTranslation';

/** What the file knows of the employee that the entitlement rules read. */
export interface EntitlementEmployee {
  id: string;
  name: string;
  hireDate: string;
  endDate: string | null;
  active: boolean;
  /** The signed-in user's own file: he does not change his own entitlement (q651-6). */
  self: boolean;
}

/**
 * The leave part of the employee file (T-0252 S1): the annual entitlement he earns today, and every dated row of it
 * (assigned or recalculated). HR with `leave.type.manage` assigns one from the company list from a date, or
 * recalculates him with a preview. 403 → a one-line "no right" (u659-4); 404 → not available.
 */
export function EmployeeEntitlementPanel({ employee }: { employee: EntitlementEmployee }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const { state, reload, setData } = useApiLoad(() => leaveApi.employeeEntitlements(client, employee.id), [client, employee.id]);
  const [assigning, setAssigning] = useState(false);
  const [recalculating, setRecalculating] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.leaveManage);
  const mayChange = canManage && !employee.self && employee.active;

  if (state.status === 'loading') return <LoadingState lines={4} />;
  if (state.status === 'failed') {
    if (state.failure.kind === 'denied') return <InlineMessage tone="info">{t('ent.file.denied')}</InlineMessage>;
    if (state.failure.code === 'NOT_FOUND') return <EmptyState icon={ScaleIcon} title={t('ent.file.title')} description={t('ent.file.notAvailable')} />;
    return <ApiFailureState failure={state.failure} onRetry={reload} />;
  }
  const list = state.data;
  const current = list.current;

  return (
    <section aria-labelledby="employee-entitlement" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h2 id="employee-entitlement" className="text-lg font-semibold">
            {t('ent.file.title')}
          </h2>
          <p className="text-sm text-muted-foreground">
            {list.days_per_year_today === null ? t('ent.file.noAnnual') : t('ent.file.today', { n: list.days_per_year_today })}
          </p>
        </div>
        {mayChange ? (
          <div className="flex flex-wrap gap-2">
            <Button type="button" variant="outline" onClick={() => setRecalculating(true)}>
              <CalculatorIcon aria-hidden="true" />
              {t('ent.file.recalc')}
            </Button>
            <Button type="button" onClick={() => setAssigning(true)}>
              <UserCheckIcon aria-hidden="true" />
              {t('ent.file.assign')}
            </Button>
          </div>
        ) : null}
      </div>
      {canManage && employee.self ? <InlineMessage tone="info">{t('ent.refusal.SELF')}</InlineMessage> : null}
      {canManage && !employee.self && !employee.active ? <InlineMessage tone="info">{t('ent.refusal.ENDED')}</InlineMessage> : null}
      <Notice text={notice} />
      <div className="rounded-card border border-border p-4 text-sm">
        {current ? (
          <>
            <p className="font-medium">{pick(current.name_ar, current.name_en)}</p>
            <p>{t(termsText(current).key, termsText(current).values)}</p>
            <p className="text-muted-foreground">{t('ent.file.since', { date: dates.civil(current.effective_from) })}</p>
          </>
        ) : (
          <p>{t('ent.file.noRow')}</p>
        )}
      </div>
      {list.items.length === 0 ? null : (
        <TableRegion label={t('ent.file.history')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('ent.file.history')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={leaveThClasses}>{t('ent.file.col.from')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.file.col.name')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.file.col.terms')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.file.col.source')}</th>
                <th scope="col" className={leaveThClasses}>{t('ent.file.col.written')}</th>
              </tr>
            </thead>
            <tbody>
              {list.items.map((row) => {
                const terms = termsText(row);
                return (
                  <tr key={row.id} className="border-t border-border">
                    <th scope="row" className={leaveThClasses}>
                      {dates.civil(row.effective_from)}
                      {current?.id === row.id ? <span className="block text-xs font-normal text-muted-foreground">{t('ent.file.inForce')}</span> : null}
                    </th>
                    <td className={leaveTdClasses}>{pick(row.name_ar, row.name_en)}</td>
                    <td className={leaveTdClasses}>{t(terms.key, terms.values)}</td>
                    <td className={leaveTdClasses}>{t(`ent.source.${row.source}`)}</td>
                    <td className={leaveTdClasses}>{dates.instant(row.written_at)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
      {assigning ? (
        <AssignDialog
          employee={employee}
          onClose={() => setAssigning(false)}
          onSaved={(saved, name) => {
            setAssigning(false);
            setData(saved);
            setNotice(t('ent.file.assigned', { name }));
          }}
        />
      ) : null}
      {recalculating ? (
        <RecalculationDialog
          employee={{ id: employee.id, name: employee.name }}
          onClose={() => setRecalculating(false)}
          onWritten={(text) => {
            setRecalculating(false);
            setNotice(text);
            reload();
          }}
        />
      ) : null}
    </section>
  );
}

/** Give him an entitlement of the list from a date. An entitlement below the law for his service then is not offered. */
function AssignDialog({
  employee,
  onClose,
  onSaved,
}: {
  employee: EntitlementEmployee;
  onClose: () => void;
  onSaved: (saved: EmployeeEntitlementList, name: string) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const entitlements = useApiLoad(() => leaveApi.listEntitlements(client), [client]);
  const start = today < employee.hireDate ? employee.hireDate : today;
  const [values, setValues] = useState<AssignValues>({ entitlement_id: '', effective_from: start });
  const [errors, setErrors] = useState<Errors<keyof AssignValues>>({});
  const [refusal, setRefusal] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const active: LeaveEntitlement[] = entitlements.state.status === 'ready' ? entitlements.state.data.items.filter((item) => item.active) : [];
  const date = values.effective_from || start;
  const chosen = active.find((item) => item.id === values.entitlement_id);

  function set<K extends keyof AssignValues>(field: K, value: AssignValues[K]) {
    setValues((prev) => {
      const next = { ...prev, [field]: value };
      // A date that makes the chosen entitlement fall below the law takes the choice back.
      const picked = active.find((item) => item.id === next.entitlement_id);
      if (picked && next.effective_from && surelyBelowLaw(picked, employee.hireDate, next.effective_from)) next.entitlement_id = '';
      return next;
    });
    setErrors((prev) => ({ ...prev, [field]: undefined }));
    setRefusal(null);
  }

  async function submit(): Promise<boolean> {
    const found = validateAssign(values, { hireDate: employee.hireDate, endDate: employee.endDate });
    setErrors(found);
    setRefusal(null);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => leaveApi.assignEntitlement(client, employee.id, values));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data, chosen ? pick(chosen.name_ar, chosen.name_en) : '');
      return false;
    }
    const key = failureRefusalKey(outcome.failure);
    setRefusal(key ? t(key, LAW_VALUES) : null);
    setFailure(key ? null : outcome.failure);
    // The refusal is also said under its field, so the focus goes there.
    const onField = outcome.failure.details.find((detail) => detail.field === 'effective_from' || detail.field === 'entitlement_id');
    const fieldKey = onField ? refusalKey(onField.code, onField.field) : null;
    if (!onField || !fieldKey) return false;
    setErrors(onField.field === 'effective_from' ? { effective_from: `leave:${fieldKey}` } : { entitlement_id: `leave:${fieldKey}` });
    return true;
  }

  const error = (field: keyof AssignValues) => (errors[field] ? t(errors[field]!, LAW_VALUES) : undefined);

  return (
    <FormDialog
      title={t('ent.assign.title', { name: employee.name })}
      description={t('ent.assign.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('ent.assign.submit')}
      // Until the list is read there is nothing to choose, so nothing to check or send (u659-5).
      hideSubmit={active.length === 0}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {refusal}
        </InlineMessage>
      ) : null}
      <Field
        className="max-w-60"
        label={t('ent.assign.from')}
        required
        hint={values.effective_from ? `${dates.civil(values.effective_from)} · ${t('ent.assign.fromHint')}` : t('ent.assign.fromHint')}
        error={error('effective_from')}
      >
        {(control) => (
          <Input
            {...control}
            name="effective_from"
            type="date"
            dir="ltr"
            min={employee.hireDate}
            max={employee.endDate ?? undefined}
            value={values.effective_from}
            onChange={(event) => set('effective_from', event.target.value)}
          />
        )}
      </Field>
      {entitlements.state.status === 'loading' ? <LoadingState lines={2} /> : null}
      {entitlements.state.status === 'failed' ? <ApiFailureState failure={entitlements.state.failure} onRetry={entitlements.reload} /> : null}
      {entitlements.state.status === 'ready' && active.length === 0 ? <InlineMessage tone="info">{t('ent.assign.none')}</InlineMessage> : null}
      {active.length > 0 ? (
        <Field label={t('ent.assign.entitlement')} required hint={t('ent.assign.lawHint')} error={error('entitlement_id')}>
          {(control) => (
            <Select {...control} name="entitlement_id" value={values.entitlement_id} onChange={(event) => set('entitlement_id', event.target.value)}>
              <option value="">{t('ent.assign.choose')}</option>
              {active.map((item) => {
                const below = surelyBelowLaw(item, employee.hireDate, date);
                const terms = item.upgrade
                  ? t('ent.termsUpgrade', { days: item.days_per_year, upgradeDays: item.upgrade.days_per_year, count: item.upgrade.after_years })
                  : t('ent.terms', { days: item.days_per_year });
                return (
                  <option key={item.id} value={item.id} disabled={below}>
                    {`${pick(item.name_ar, item.name_en)} — ${terms}${below ? ` (${t('ent.assign.belowLaw')})` : ''}`}
                  </option>
                );
              })}
            </Select>
          )}
        </Field>
      ) : null}
    </FormDialog>
  );
}
