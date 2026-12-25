import { CalendarOffIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, NETWORK_FAILURE, callApi, failureFromResponse, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, FormDialog, Ltr, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { type Errors, type HolidayValues, serverFieldErrors, toHolidayInput, validateHoliday } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { Holiday } from './leaveTypes';
import { leaveTdClasses, leaveThClasses } from './leaveUi';
import { LeaveEntitlementsPanel } from './LeaveEntitlementsPanel';
import { LeaveTypesPanel } from './LeaveTypesPage';
import { useLeaveTranslation } from './useLeaveTranslation';

type Tab = 'types' | 'entitlements' | 'holidays';

const TABS: readonly Tab[] = ['types', 'entitlements', 'holidays'];

/**
 * `/admin/leave` — leave types (the law's and the company's own, versioned; T-0248), annual entitlements (T-0252) and
 * public holidays per year.
 */
export function LeaveAdminPage() {
  const { t } = useLeaveTranslation();
  // `?tab=holidays` / `?tab=entitlements` opens that tab directly (links from the settings hub, T-0146).
  const [tab, setTab] = useState<Tab>(() => {
    const asked = new URLSearchParams(window.location.search).get('tab');
    return TABS.find((key) => key === asked) ?? 'types';
  });
  return (
    <>
      <PageHeader title={t('admin.title')} subtitle={t('admin.subtitle')} />
      <FilterTabs
        label={t('admin.title')}
        value={tab}
        onChange={setTab}
        tabs={[
          { key: 'types', label: t('admin.tab.types') },
          { key: 'entitlements', label: t('admin.tab.entitlements') },
          { key: 'holidays', label: t('admin.tab.holidays') },
        ]}
      />
      {tab === 'types' ? <LeaveTypesPanel /> : tab === 'entitlements' ? <LeaveEntitlementsPanel /> : <HolidaysPanel />}
    </>
  );
}

function HolidaysPanel() {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const today = useTodayCivilDate();
  const thisYear = Number(today.slice(0, 4));
  const [year, setYear] = useState(thisYear);
  const { state, reload } = useApiLoad(() => leaveApi.listHolidays(client, year), [client, year]);
  const [adding, setAdding] = useState(false);
  const [deleting, setDeleting] = useState<Holiday | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.leaveManage);

  return (
    <>
      <div className="mb-4 flex flex-wrap items-end gap-4">
        <Field label={t('holidays.year')} className="w-40">
          {(control) => (
            <Select {...control} name="year" value={year} onChange={(event) => setYear(Number(event.target.value))}>
              {[thisYear - 1, thisYear, thisYear + 1, thisYear + 2].map((value) => (
                <option key={value} value={value}>
                  {value}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {canManage ? (
          <Button type="button" onClick={() => setAdding(true)}>
            <PlusIcon aria-hidden="true" />
            {t('holidays.add')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 ? (
        <EmptyState icon={CalendarOffIcon} title={t('holidays.emptyTitle')} description={t('holidays.empty', { year })} />
      ) : (
        <TableRegion label={t('holidays.caption', { year })}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('holidays.caption', { year })}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={leaveThClasses}>{t('holidays.col.date')}</th>
                <th scope="col" className={leaveThClasses}>{t('holidays.col.name')}</th>
                <th scope="col" className={leaveThClasses}>{t('holidays.col.code')}</th>
                {canManage ? <th scope="col" className={leaveThClasses}>{t('types.col.actions')}</th> : null}
              </tr>
            </thead>
            <tbody>
              {state.data.items.map((holiday) => {
                const name = pick(holiday.name_ar, holiday.name_en);
                return (
                  <tr key={holiday.id} className="border-t border-border">
                    <td className={leaveTdClasses}>{dates.civil(holiday.holiday_date)}</td>
                    <th scope="row" className={leaveThClasses}>{name}</th>
                    <td className={leaveTdClasses}>
                      <Ltr>{holiday.code}</Ltr>
                    </td>
                    {canManage ? (
                      <td className={leaveTdClasses}>
                        <Button
                          type="button"
                          size="sm"
                          variant="outline"
                          aria-label={t('holidays.deleteRow', { name, date: dates.civil(holiday.holiday_date) })}
                          onClick={() => setDeleting(holiday)}
                        >
                          {t('holidays.delete')}
                        </Button>
                      </td>
                    ) : null}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
      {adding ? (
        <HolidayDialog
          year={year}
          onClose={() => setAdding(false)}
          onSaved={(holiday) => {
            setAdding(false);
            setNotice(t('holidays.added', { name: pick(holiday.name_ar, holiday.name_en) }));
            reload();
          }}
        />
      ) : null}
      {deleting ? (
        <DeleteHolidayDialog
          holiday={deleting}
          onClose={() => setDeleting(null)}
          onDeleted={() => {
            setNotice(t('holidays.deleted', { name: pick(deleting.name_ar, deleting.name_en) }));
            setDeleting(null);
            reload();
          }}
        />
      ) : null}
    </>
  );
}

function HolidayDialog({ year, onClose, onSaved }: { year: number; onClose: () => void; onSaved: (holiday: Holiday) => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [values, setValues] = useState<HolidayValues>({ holiday_date: '', code: '', name_ar: '', name_en: '' });
  const [errors, setErrors] = useState<Errors<keyof HolidayValues>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    const found = validateHoliday(values);
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => leaveApi.createHoliday(client, toHolidayInput(values)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, ['holiday_date', 'code', 'name_ar', 'name_en'] as const);
    setErrors(server);
    setFailure(outcome.failure);
    return Object.keys(server).length > 0;
  }

  const error = (field: keyof HolidayValues) => (errors[field] ? t(errors[field]!) : undefined);
  const input = (field: keyof HolidayValues, extra: { type?: string; dir?: 'ltr'; hint?: string } = {}) => (
    <Field label={t(`holidays.field.${field}`)} required hint={extra.hint} error={error(field)}>
      {(control) => (
        <Input
          {...control}
          name={field}
          type={extra.type ?? 'text'}
          dir={extra.dir}
          autoComplete="off"
          min={field === 'holiday_date' ? `${year}-01-01` : undefined}
          value={values[field]}
          onChange={(event) => {
            const value = field === 'code' ? event.target.value.toUpperCase() : event.target.value;
            setValues((prev) => ({ ...prev, [field]: value }));
          }}
        />
      )}
    </Field>
  );

  return (
    <FormDialog
      title={t('holidays.dialogTitle')}
      description={t('holidays.dialogDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      {input('holiday_date', { type: 'date', dir: 'ltr', hint: values.holiday_date ? dates.civil(values.holiday_date) : undefined })}
      {input('name_ar')}
      {input('name_en', { dir: 'ltr' })}
      {input('code', { dir: 'ltr', hint: t('holidays.codeHint') })}
    </FormDialog>
  );
}

function DeleteHolidayDialog({ holiday, onClose, onDeleted }: { holiday: Holiday; onClose: () => void; onDeleted: () => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    // 204 has no body: the outcome is read from the status only.
    try {
      const result = await leaveApi.deleteHoliday(client, holiday.id);
      setSaving(false);
      if (result.response.ok) {
        onDeleted();
        return false;
      }
      setFailure(failureFromResponse(result.response, result.error));
    } catch {
      setSaving(false);
      setFailure(NETWORK_FAILURE);
    }
    return false;
  }

  return (
    <FormDialog
      title={t('holidays.deleteTitle')}
      description={t('holidays.deleteDescription', { name: pick(holiday.name_ar, holiday.name_en), date: dates.civil(holiday.holiday_date) })}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('holidays.delete')}
      submitVariant="destructive"
    />
  );
}
