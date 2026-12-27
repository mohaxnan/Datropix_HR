import { CalendarOffIcon, CircleCheckIcon, ClockIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, NETWORK_FAILURE, callApi, failureFromResponse, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, CheckboxField, FormDialog, Ltr, Notice, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { HolidayEditResult } from './HolidayEditResult';
import { useHolidayDates } from './useHolidayDates';
import { HolidayScopeFields, type HolidayPlaces, useHolidayPlaces, useScopeText } from './HolidayPlaces';
import {
  EMPTY_HOLIDAY,
  type HolidayField,
  type HolidayValues,
  MAX_HOLIDAY_DESCRIPTION,
  holidayServerErrors,
  holidayStatus,
  holidayValuesOf,
  proposedCount,
  toHolidayInput,
  validateHoliday,
} from './holidaysModel';
import { leaveApi } from './leaveApi';
import type { Errors } from './leaveModel';
import type { Holiday, HolidayEdit } from './leaveTypes';
import { leaveTdClasses, leaveThClasses } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';

const textareaClasses =
  'w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border';

/** The first year the server lists holidays for (contract: `year` 2000–2100). */
const FIRST_HOLIDAY_YEAR = 2000;
const LAST_HOLIDAY_YEAR = 2100;

/** Every year that can be read, up to two years ahead: older years stay readable for audit (u764-10). */
export function holidayYears(thisYear: number): number[] {
  const last = Math.min(thisYear + 2, LAST_HOLIDAY_YEAR);
  return Array.from({ length: Math.max(last - FIRST_HOLIDAY_YEAR + 1, 1) }, (_, index) => FIRST_HOLIDAY_YEAR + index);
}

type Editing = { mode: 'add' } | { mode: 'edit'; holiday: Holiday } | { mode: 'confirm'; holiday: Holiday };

/**
 * The holidays tab of `/admin/leave` (T-0254 S4): the holidays that touch a year as ranges, whom each applies to, and
 * whether it is only proposed (seeded dates HR has not confirmed: shown, never applied). Readers with
 * `leave.request.read` see the list; `leave.type.manage` adds, edits, confirms and deletes. An edit or a confirmation
 * tells what it did to the leave requests of its old and new days.
 */
export function HolidaysPanel() {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const holidayDates = useHolidayDates();
  const permissions = usePermissions();
  const today = useTodayCivilDate();
  const thisYear = Number(today.slice(0, 4));
  const [year, setYear] = useState(thisYear);
  const { state, reload } = useApiLoad(() => leaveApi.listHolidays(client, year), [client, year]);
  const places = useHolidayPlaces();
  const scopeText = useScopeText(places);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [deleting, setDeleting] = useState<Holiday | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [effects, setEffects] = useState<HolidayEdit | null>(null);
  const canManage = permissions.can(PERMISSION.leaveManage);
  const items = state.status === 'ready' ? state.data.items : [];
  const proposed = proposedCount(items);

  const saved = (text: string, edit: HolidayEdit | null) => {
    setEditing(null);
    setNotice(text);
    setEffects(edit);
    reload();
  };

  return (
    <>
      <div className="mb-4 flex flex-wrap items-end gap-4">
        <Field label={t('holidays.year')} className="w-40">
          {(control) => (
            <Select {...control} name="year" value={year} onChange={(event) => setYear(Number(event.target.value))}>
              {holidayYears(thisYear).map((value) => (
                <option key={value} value={value}>
                  {value}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {canManage ? (
          <Button type="button" onClick={() => setEditing({ mode: 'add' })}>
            <PlusIcon aria-hidden="true" />
            {t('holidays.add')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {effects ? <HolidayEditResult edit={effects} onDismiss={() => setEffects(null)} /> : null}
      {proposed > 0 ? (
        <InlineMessage tone="warning" className="mb-4">
          {t(canManage ? 'holidays.proposedNote' : 'holidays.proposedNoteRead', { count: proposed })}
        </InlineMessage>
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : items.length === 0 ? (
        <EmptyState icon={CalendarOffIcon} title={t('holidays.emptyTitle')} description={t('holidays.empty', { year })} />
      ) : (
        <TableRegion label={t('holidays.caption', { year })}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('holidays.caption', { year })}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={leaveThClasses}>{t('holidays.col.date')}</th>
                <th scope="col" className={leaveThClasses}>{t('holidays.col.name')}</th>
                <th scope="col" className={leaveThClasses}>{t('holidays.col.scope')}</th>
                <th scope="col" className={leaveThClasses}>{t('holidays.col.status')}</th>
                {canManage ? <th scope="col" className={leaveThClasses}>{t('types.col.actions')}</th> : null}
              </tr>
            </thead>
            <tbody>
              {items.map((holiday) => {
                const name = pick(holiday.name_ar, holiday.name_en);
                const when = holidayDates(holiday);
                const isProposed = holidayStatus(holiday) === 'PROPOSED';
                return (
                  <tr key={holiday.id} className="border-t border-border">
                    <td className={leaveTdClasses}>{when}</td>
                    <th scope="row" className={`${leaveThClasses} align-top`}>
                      <span className="block">{name}</span>
                      <span className="block text-xs font-normal text-muted-foreground">
                        <Ltr>{holiday.code}</Ltr>
                      </span>
                      {holiday.description ? <span className="mt-1 block text-xs font-normal text-muted-foreground">{holiday.description}</span> : null}
                      {holiday.extends_probation ? (
                        <span className="mt-1 block text-xs font-normal text-muted-foreground">{t('holidays.extendsProbation')}</span>
                      ) : null}
                    </th>
                    <td className={leaveTdClasses}>{scopeText(holiday)}</td>
                    <td className={leaveTdClasses}>
                      {isProposed ? (
                        <Badge tone="warning" icon={ClockIcon}>
                          {t('holidays.status.PROPOSED')}
                        </Badge>
                      ) : (
                        <Badge tone="success" icon={CircleCheckIcon}>
                          {t('holidays.status.CONFIRMED')}
                        </Badge>
                      )}
                    </td>
                    {canManage ? (
                      <td className={leaveTdClasses}>
                        <div className="flex flex-wrap gap-2">
                          {isProposed ? (
                            <Button
                              type="button"
                              size="sm"
                              aria-label={t('holidays.confirmRow', { name, date: when })}
                              onClick={() => setEditing({ mode: 'confirm', holiday })}
                            >
                              {t('holidays.confirm')}
                            </Button>
                          ) : null}
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            aria-label={t('holidays.editRow', { name, date: when })}
                            onClick={() => setEditing({ mode: 'edit', holiday })}
                          >
                            {t('holidays.edit')}
                          </Button>
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            aria-label={t('holidays.deleteRow', { name, date: when })}
                            onClick={() => setDeleting(holiday)}
                          >
                            {t('holidays.delete')}
                          </Button>
                        </div>
                      </td>
                    ) : null}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
      {editing?.mode === 'confirm' ? (
        <ConfirmHolidayDialog
          holiday={editing.holiday}
          onClose={(gone) => {
            setEditing(null);
            if (gone) reload();
          }}
          onSaved={(edit) => saved(t('holidays.confirmed', { name: pick(edit.holiday.name_ar, edit.holiday.name_en) }), edit)}
        />
      ) : editing ? (
        <HolidayDialog
          year={year}
          holiday={editing.mode === 'edit' ? editing.holiday : null}
          places={places}
          onClose={() => setEditing(null)}
          onSaved={(holiday, edit) =>
            saved(t(edit ? 'holidays.updated' : 'holidays.added', { name: pick(holiday.name_ar, holiday.name_en) }), edit)
          }
        />
      ) : null}
      {deleting ? (
        <DeleteHolidayDialog
          holiday={deleting}
          onClose={() => setDeleting(null)}
          onDeleted={() => {
            setNotice(t('holidays.deleted', { name: pick(deleting.name_ar, deleting.name_en) }));
            setEffects(null);
            setDeleting(null);
            reload();
          }}
        />
      ) : null}
    </>
  );
}

/** Add (POST, confirmed at once) or edit (PUT: every field is sent, the status kept). */
function HolidayDialog({
  year,
  holiday,
  places,
  onClose,
  onSaved,
}: {
  year: number;
  holiday: Holiday | null;
  places: HolidayPlaces;
  onClose: () => void;
  /** `edit` is the server's account of the recount (edits only). */
  onSaved: (holiday: Holiday, edit: HolidayEdit | null) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [values, setValues] = useState<HolidayValues>(() => (holiday ? holidayValuesOf(holiday) : EMPTY_HOLIDAY));
  const [errors, setErrors] = useState<Errors<HolidayField>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const set = (patch: Partial<HolidayValues>) => {
    setValues((prev) => ({ ...prev, ...patch }));
    setErrors((prev) => {
      const next = { ...prev };
      for (const key of Object.keys(patch) as HolidayField[]) delete next[key];
      // Choosing a place answers «choose at least one place».
      if ('work_location_ids' in patch || 'area_ids' in patch || 'org_unit_ids' in patch) delete next.applies_to;
      return next;
    });
  };

  async function submit(): Promise<boolean> {
    const found = validateHoliday(values);
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const body = toHolidayInput(values);
    if (holiday) {
      const outcome = await callApi(() => leaveApi.updateHoliday(client, holiday.id, body));
      setSaving(false);
      if (outcome.ok) {
        onSaved(outcome.data.holiday, outcome.data);
        return false;
      }
      return refused(outcome.failure);
    }
    const outcome = await callApi(() => leaveApi.createHoliday(client, body));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data, null);
      return false;
    }
    return refused(outcome.failure);
  }

  function refused(found: ApiFailure): boolean {
    const server = holidayServerErrors(found.details);
    setErrors(server);
    setFailure(found);
    return Object.keys(server).length > 0;
  }

  const error = (field: HolidayField) => (errors[field] ? t(errors[field]!) : undefined);
  const text = (
    field: 'holiday_date' | 'end_date' | 'code' | 'name_ar' | 'name_en',
    extra: { type?: string; dir?: 'ltr'; hint?: string; required?: boolean } = {},
  ) => (
    <Field label={t(`holidays.field.${field}`)} required={extra.required ?? true} hint={extra.hint} error={error(field)}>
      {(control) => (
        <Input
          {...control}
          name={field}
          type={extra.type ?? 'text'}
          dir={extra.dir}
          autoComplete="off"
          min={field === 'holiday_date' && !holiday ? `${year}-01-01` : field === 'end_date' ? values.holiday_date || undefined : undefined}
          value={values[field]}
          onChange={(event) => set({ [field]: field === 'code' ? event.target.value.toUpperCase() : event.target.value } as Partial<HolidayValues>)}
        />
      )}
    </Field>
  );
  const shown = (day: string) => (day ? dates.civil(day) : undefined);

  return (
    <FormDialog
      title={t(holiday ? 'holidays.editTitle' : 'holidays.dialogTitle')}
      description={t(holiday ? 'holidays.editDescription' : 'holidays.dialogDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      wide
      stickyActions
    >
      <div className="grid gap-4 sm:grid-cols-2">
        {text('holiday_date', { type: 'date', dir: 'ltr', hint: shown(values.holiday_date) })}
        {text('end_date', { type: 'date', dir: 'ltr', required: false, hint: shown(values.end_date) ?? t('holidays.endHint', { n: 60 }) })}
      </div>
      {text('name_ar')}
      {text('name_en', { dir: 'ltr' })}
      {text('code', { dir: 'ltr', hint: t('holidays.codeHint') })}
      <Field label={t('holidays.field.description')} hint={t('holidays.descriptionHint', { n: MAX_HOLIDAY_DESCRIPTION })} error={error('description')}>
        {(control) => (
          <textarea
            {...control}
            name="description"
            rows={2}
            className={textareaClasses}
            value={values.description}
            onChange={(event) => set({ description: event.target.value })}
          />
        )}
      </Field>
      <HolidayScopeFields values={values} errors={errors} places={places} onChange={set} />
      <div>
        <CheckboxField
          name="extends_probation"
          label={t('holidays.field.extends_probation')}
          checked={values.extends_probation}
          onChange={(checked) => set({ extends_probation: checked })}
        />
        <p className="text-xs text-muted-foreground">{t('holidays.extendsProbationHint')}</p>
      </div>
      {holiday && holidayStatus(holiday) === 'PROPOSED' ? <p className="text-sm text-muted-foreground">{t('holidays.stillProposed')}</p> : null}
    </FormDialog>
  );
}

/**
 * A proposed (seeded) holiday becomes CONFIRMED with the dates shown: from then on it applies. A refusal is said in
 * words with what to do (u764-2): the dates or places must be edited first, or the holiday is gone (`onClose(true)`
 * then reads the list again).
 */
function ConfirmHolidayDialog({
  holiday,
  onClose,
  onSaved,
}: {
  holiday: Holiday;
  onClose: (gone?: boolean) => void;
  onSaved: (edit: HolidayEdit) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const holidayDates = useHolidayDates();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [gone, setGone] = useState(false);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    setRefusal(null);
    const outcome = await callApi(() => leaveApi.updateHoliday(client, holiday.id, toHolidayInput(holidayValuesOf(holiday), { confirm: true })));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    if (outcome.failure.code === 'NOT_FOUND') {
      setGone(true);
      return false;
    }
    const reason = Object.values(holidayServerErrors(outcome.failure.details))[0];
    if (reason) setRefusal(reason);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('holidays.confirmTitle')}
      description={t('holidays.confirmDescription', { name: pick(holiday.name_ar, holiday.name_en), date: holidayDates(holiday) })}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={() => onClose(gone)}
      onSubmit={submit}
      submitLabel={t('holidays.confirm')}
      hideSubmit={gone}
      dismissLabel={gone ? t('common.close') : undefined}
    >
      {gone ? (
        <InlineMessage tone="danger" role="alert">
          {t('holidays.error.GONE')}
        </InlineMessage>
      ) : refusal ? (
        <InlineMessage tone="danger" role="alert">
          {t('holidays.error.confirmFirst', { reason: t(refusal) })}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

function DeleteHolidayDialog({ holiday, onClose, onDeleted }: { holiday: Holiday; onClose: () => void; onDeleted: () => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const holidayDates = useHolidayDates();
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
      description={t(holidayStatus(holiday) === 'PROPOSED' ? 'holidays.deleteProposedDescription' : 'holidays.deleteDescription', {
        name: pick(holiday.name_ar, holiday.name_en),
        date: holidayDates(holiday),
      })}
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
