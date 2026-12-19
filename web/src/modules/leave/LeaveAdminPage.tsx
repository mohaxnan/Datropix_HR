import { CalendarOffIcon, ListChecksIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, NETWORK_FAILURE, callApi, failureFromResponse, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CheckboxField, FilterTabs, FormDialog, Ltr, Notice, NotSet, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import {
  type Errors,
  type HolidayValues,
  type TypeVersionField,
  type TypeVersionValues,
  payPercent,
  serverFieldErrors,
  toHolidayInput,
  toTypeVersionInput,
  typeToVersionValues,
  validateHoliday,
  validateTypeVersion,
  dayWords,
} from './leaveModel';
import { leaveApi } from './leaveApi';
import { BALANCE_RULES, DAY_COUNTS, type Holiday, type LeaveType } from './leaveTypes';
import { leaveTdClasses, leaveThClasses } from './leaveUi';
import { SickPaperQuestion } from './SickPaperQuestion';
import { useLeaveTranslation } from './useLeaveTranslation';

type Tab = 'types' | 'holidays';

/** `/admin/leave` — leave types (law parameters as data, versioned) and public holidays per year. */
export function LeaveAdminPage() {
  const { t } = useLeaveTranslation();
  // `?tab=holidays` opens the holidays directly (links from the settings hub, T-0146).
  const [tab, setTab] = useState<Tab>(() =>
    new URLSearchParams(window.location.search).get('tab') === 'holidays' ? 'holidays' : 'types',
  );
  return (
    <>
      <PageHeader title={t('admin.title')} subtitle={t('admin.subtitle')} />
      <FilterTabs
        label={t('admin.title')}
        value={tab}
        onChange={setTab}
        tabs={[
          { key: 'types', label: t('admin.tab.types') },
          { key: 'holidays', label: t('admin.tab.holidays') },
        ]}
      />
      {tab === 'types' ? <TypesPanel /> : <HolidaysPanel />}
    </>
  );
}

function TypesPanel() {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const { state, reload } = useApiLoad(() => leaveApi.listTypes(client), [client]);
  const [editing, setEditing] = useState<LeaveType | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.leaveManage);

  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  if (state.data.items.length === 0) {
    return <EmptyState icon={ListChecksIcon} title={t('types.emptyTitle')} description={t('types.empty')} />;
  }

  function saved(type: LeaveType) {
    setEditing(null);
    setNotice(t('types.saved', { name: pick(type.name_ar, type.name_en), date: dates.civil(type.effective_from) }));
    // The list shows the version in force today: a future version only appears from its date.
    reload();
  }

  const entitlement = (type: LeaveType) => {
    if (type.balance_rule === 'ACCRUAL') {
      return type.annual_days_after && type.threshold_years
        ? t('types.accrualAfter', { days: type.annual_days, after: type.annual_days_after, years: type.threshold_years })
        : t('types.accrual', { days: type.annual_days ?? 0 });
    }
    if (type.balance_rule === 'SICK_TIERS') {
      return (type.pay_tiers ?? []).map((tier) => t('types.tier', { days: t('common.days', { ...dayWords(tier.days) }), pay: payPercent(tier.pay_bp) })).join(' · ');
    }
    return t('types.noBalance');
  };

  return (
    <>
      <Notice text={notice} />
      <SickPaperQuestion
        types={state.data.items}
        onAnswered={(text) => {
          setNotice(text);
          reload();
        }}
      />
      <TableRegion label={t('types.caption')}>
        <table className="w-full text-sm">
          <caption className="sr-only">{t('types.caption')}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={leaveThClasses}>{t('types.col.name')}</th>
              <th scope="col" className={leaveThClasses}>{t('types.col.entitlement')}</th>
              <th scope="col" className={leaveThClasses}>{t('types.col.counting')}</th>
              <th scope="col" className={leaveThClasses}>{t('types.col.pay')}</th>
              <th scope="col" className={leaveThClasses}>{t('types.col.limits')}</th>
              <th scope="col" className={leaveThClasses}>{t('types.col.since')}</th>
              {canManage ? <th scope="col" className={leaveThClasses}>{t('types.col.actions')}</th> : null}
            </tr>
          </thead>
          <tbody>
            {state.data.items.map((type) => {
              const limits = [
                type.min_days ? t('types.min', { n: type.min_days }) : null,
                type.max_days ? t('types.max', { n: type.max_days }) : null,
                type.once_per_employment ? t('types.once') : null,
                type.min_service_days ? t('types.service', { n: type.min_service_days }) : null,
                type.gender ? t(`types.gender.${type.gender}`) : null,
                typeof type.paper_after_days !== 'number' ? null : type.paper_after_days === 0 ? t('types.paperAlways') : t('types.paperAfter', { n: type.paper_after_days }),
              ].filter(Boolean);
              const name = pick(type.name_ar, type.name_en);
              return (
                <tr key={type.id} className="border-t border-border">
                  <th scope="row" className={leaveThClasses}>
                    {name}
                    <span className="block text-xs font-normal text-muted-foreground">
                      <Ltr>{type.code}</Ltr>
                      {type.enabled ? '' : ` · ${t('types.disabled')}`}
                    </span>
                  </th>
                  <td className={leaveTdClasses}>{entitlement(type)}</td>
                  <td className={leaveTdClasses}>{t(`dayCount.${type.day_count}`)}</td>
                  <td className={leaveTdClasses}>
                    {type.balance_rule === 'SICK_TIERS' ? t('types.byTier') : t('types.pay', { pay: payPercent(type.pay_bp) })}
                  </td>
                  <td className={leaveTdClasses}>{limits.length ? limits.join(' · ') : <NotSet />}</td>
                  <td className={leaveTdClasses}>{dates.civil(type.effective_from)}</td>
                  {canManage ? (
                    <td className={leaveTdClasses}>
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        aria-label={t('types.newVersionRow', { name })}
                        onClick={() => setEditing(type)}
                      >
                        {t('types.newVersion')}
                      </Button>
                    </td>
                  ) : null}
                </tr>
              );
            })}
          </tbody>
        </table>
      </TableRegion>
      {editing ? <TypeVersionDialog type={editing} onClose={() => setEditing(null)} onSaved={saved} /> : null}
    </>
  );
}

function TypeVersionDialog({ type, onClose, onSaved }: { type: LeaveType; onClose: () => void; onSaved: (type: LeaveType) => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<TypeVersionValues>(() => typeToVersionValues(type, today));
  const [errors, setErrors] = useState<Errors<TypeVersionField>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  function set<K extends keyof TypeVersionValues>(field: K, value: TypeVersionValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  async function submit(): Promise<boolean> {
    const found = validateTypeVersion(values);
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => leaveApi.createTypeVersion(client, type.code, toTypeVersionInput(values)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fields: readonly TypeVersionField[] = [
      'effective_from',
      'name_ar',
      'name_en',
      'balance_rule',
      'day_count',
      'annual_days',
      'annual_days_after',
      'threshold_years',
      'min_days',
      'max_days',
      'min_service_days',
      'gender',
    ];
    const paper = serverFieldErrors(outcome.failure.details, ['paper_after_days'] as const);
    const server = serverFieldErrors(outcome.failure.details, fields);
    const pay = serverFieldErrors(outcome.failure.details, ['pay_bp'] as const);
    const all = { ...server, ...(pay.pay_bp ? { pay_percent: pay.pay_bp } : {}), ...(paper.paper_after_days ? { paper_days: paper.paper_after_days } : {}) };
    setErrors(all);
    setFailure(outcome.failure);
    return Object.keys(all).length > 0;
  }

  const error = (field: TypeVersionField) => (errors[field] ? t(errors[field]!) : undefined);
  const text = (field: TypeVersionField, label: string, options: { required?: boolean; hint?: string; numeric?: boolean } = {}) => (
    <Field label={label} required={options.required} hint={options.hint} error={error(field)}>
      {(control) => (
        <Input
          {...control}
          name={field}
          dir={options.numeric || field === 'name_en' ? 'ltr' : undefined}
          inputMode={options.numeric ? 'numeric' : undefined}
          type={field === 'effective_from' ? 'date' : 'text'}
          value={values[field] as string}
          onChange={(event) => set(field, event.target.value as never)}
        />
      )}
    </Field>
  );
  const accrual = values.balance_rule === 'ACCRUAL';

  return (
    <FormDialog
      title={t('types.dialogTitle', { name: pick(type.name_ar, type.name_en) })}
      description={t('types.dialogDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      wide
    >
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {text('effective_from', t('types.field.effective_from'), { required: true, hint: t('types.hint.effective_from') })}
        <div />
        {text('name_ar', t('types.field.name_ar'), { required: true })}
        {text('name_en', t('types.field.name_en'), { required: true })}
        <Field label={t('types.field.balance_rule')} required error={error('balance_rule')}>
          {(control) => (
            <Select
              {...control}
              name="balance_rule"
              value={values.balance_rule}
              onChange={(event) => set('balance_rule', event.target.value as TypeVersionValues['balance_rule'])}
            >
              {BALANCE_RULES.map((rule) => (
                <option key={rule} value={rule} disabled={rule === 'SICK_TIERS' && !values.pay_tiers}>
                  {t(`balanceRule.${rule}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('types.field.day_count')} required error={error('day_count')}>
          {(control) => (
            <Select
              {...control}
              name="day_count"
              value={values.day_count}
              onChange={(event) => set('day_count', event.target.value as TypeVersionValues['day_count'])}
            >
              {DAY_COUNTS.map((count) => (
                <option key={count} value={count}>
                  {t(`dayCount.${count}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {accrual ? (
          <>
            {text('annual_days', t('types.field.annual_days'), { required: true, numeric: true })}
            {text('threshold_years', t('types.field.threshold_years'), { numeric: true })}
            {text('annual_days_after', t('types.field.annual_days_after'), { numeric: true })}
          </>
        ) : null}
        {values.balance_rule !== 'SICK_TIERS'
          ? text('pay_percent', t('types.field.pay_percent'), { required: true, numeric: true, hint: t('types.hint.pay') })
          : null}
        {text('min_days', t('types.field.min_days'), { numeric: true })}
        {text('max_days', t('types.field.max_days'), { numeric: true })}
        {text('min_service_days', t('types.field.min_service_days'), { required: true, numeric: true })}
        <Field label={t('types.field.gender')} error={error('gender')}>
          {(control) => (
            <Select
              {...control}
              name="gender"
              value={values.gender}
              onChange={(event) => set('gender', event.target.value as TypeVersionValues['gender'])}
            >
              <option value="">{t('types.gender.ANY')}</option>
              <option value="MALE">{t('types.gender.MALE')}</option>
              <option value="FEMALE">{t('types.gender.FEMALE')}</option>
            </Select>
          )}
        </Field>
      </div>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('types.field.paper_rule')} hint={t('types.hint.paper')}>
          {(control) => (
            <Select
              {...control}
              name="paper_rule"
              value={values.paper_rule}
              onChange={(event) => set('paper_rule', event.target.value as TypeVersionValues['paper_rule'])}
            >
              {(['NEVER', 'AFTER', 'ALWAYS'] as const).map((rule) => (
                <option key={rule} value={rule}>
                  {t(`types.paperRule.${rule}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {values.paper_rule === 'AFTER' ? text('paper_days', t('types.field.paper_days'), { required: true, numeric: true }) : null}
      </div>
      {values.balance_rule === 'SICK_TIERS' ? <p className="text-xs text-muted-foreground">{t('types.tiersKept')}</p> : null}
      <CheckboxField name="once_per_employment" label={t('types.field.once')} checked={values.once_per_employment} onChange={(v) => set('once_per_employment', v)} />
      <CheckboxField name="enabled" label={t('types.field.enabled')} checked={values.enabled} onChange={(v) => set('enabled', v)} />
    </FormDialog>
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
