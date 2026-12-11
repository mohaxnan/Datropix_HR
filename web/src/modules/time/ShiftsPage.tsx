import { CalendarClockIcon, MoonIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, NETWORK_FAILURE, callApi, failureFromResponse, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CheckboxField, FilterTabs, FormDialog, Ltr, Notice, NotSet, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { peopleApi } from '@/modules/people/peopleApi';
import {
  EMPTY_SHIFT_FORM,
  type Errors,
  GRACE_MAX,
  ISO_WEEK_ORDER,
  type ShiftFormField,
  type ShiftFormValues,
  isOvernight,
  serverFieldErrors,
  shiftToForm,
  toShiftDetails,
  toShiftInput,
  validateShiftForm,
} from './timeModel';
import { timeApi } from './timeApi';
import type { Shift, ShiftAssignment } from './timeTypes';
import { EmployeeSelect, timeTdClasses, timeThClasses, useEmployeeDirectory, useShifts } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

type View = 'shifts' | 'assignments';

/** `/admin/time` — shifts (hours, grace, work days, default) and who works which shift. */
export function ShiftsPage() {
  const { t } = useTimeTranslation();
  const [view, setView] = useState<View>('shifts');
  return (
    <>
      <PageHeader title={t('shifts.title')} subtitle={t('shifts.subtitle')} />
      <FilterTabs
        label={t('shifts.title')}
        value={view}
        onChange={setView}
        tabs={[
          { key: 'shifts', label: t('shifts.tab.shifts') },
          { key: 'assignments', label: t('shifts.tab.assignments') },
        ]}
      />
      {view === 'shifts' ? <ShiftsView /> : <AssignmentsView />}
    </>
  );
}

/** "Sun, Mon, Tue" — ISO weekdays in Saudi week order. */
export function useWorkDaysLabel() {
  const { t } = useTimeTranslation();
  return (days: readonly number[]) =>
    ISO_WEEK_ORDER.filter((day) => days.includes(day))
      .map((day) => t(`weekday.${day}`))
      .join('، ');
}

function ShiftsView() {
  const { t } = useTimeTranslation();
  const pick = usePick();
  const permissions = usePermissions();
  const workDays = useWorkDaysLabel();
  const { shifts } = useShifts();
  const [editing, setEditing] = useState<Shift | 'new' | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.timeShiftManage);

  if (shifts.state.status === 'loading') return <LoadingState lines={5} />;
  if (shifts.state.status === 'failed') return <ApiFailureState failure={shifts.state.failure} onRetry={shifts.reload} />;
  const list = shifts.state.data.items;

  return (
    <>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-muted-foreground">{t('shifts.hint')}</p>
        {canManage ? (
          <Button type="button" onClick={() => setEditing('new')}>
            <PlusIcon aria-hidden="true" />
            {t('shifts.add')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {list.length === 0 ? (
        <EmptyState icon={CalendarClockIcon} title={t('shifts.emptyTitle')} description={t('shifts.empty')} />
      ) : (
        <TableRegion label={t('shifts.caption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('shifts.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={timeThClasses}>{t('shifts.col.name')}</th>
                <th scope="col" className={timeThClasses}>{t('shifts.col.hours')}</th>
                <th scope="col" className={timeThClasses}>{t('shifts.col.grace')}</th>
                <th scope="col" className={timeThClasses}>{t('shifts.col.days')}</th>
                <th scope="col" className={timeThClasses}>{t('shifts.col.state')}</th>
                {canManage ? <th scope="col" className={timeThClasses}>{t('shifts.col.actions')}</th> : null}
              </tr>
            </thead>
            <tbody>
              {list.map((shift) => {
                const name = pick(shift.name_ar, shift.name_en);
                return (
                  <tr key={shift.id} className="border-t border-border">
                    <th scope="row" className={timeThClasses}>
                      {name}
                      <span className="block text-xs font-normal text-muted-foreground">
                        <Ltr>{shift.code}</Ltr>
                      </span>
                    </th>
                    <td className={timeTdClasses}>
                      <Ltr>
                        {shift.start_time}–{shift.end_time}
                      </Ltr>
                      {shift.overnight ? (
                        <span className="ms-2 inline-flex items-center gap-1 text-xs text-muted-foreground">
                          <MoonIcon className="size-3.5" aria-hidden="true" />
                          {t('shifts.overnight')}
                        </span>
                      ) : null}
                    </td>
                    <td className={`${timeTdClasses} tabular-nums`}>{t('common.minutes', { n: shift.grace_minutes })}</td>
                    <td className={timeTdClasses}>{workDays(shift.work_days)}</td>
                    <td className={timeTdClasses}>
                      {shift.is_default ? <span className="font-medium">{t('shifts.default')}</span> : null}
                      {shift.is_default ? ' · ' : null}
                      {shift.active ? t('shifts.active') : t('shifts.inactive')}
                    </td>
                    {canManage ? (
                      <td className={timeTdClasses}>
                        <Button
                          type="button"
                          size="sm"
                          variant="outline"
                          onClick={() => setEditing(shift)}
                          aria-label={t('shifts.editRow', { name })}
                        >
                          <PencilIcon aria-hidden="true" />
                          {t('shifts.edit')}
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
      {editing ? (
        <ShiftDialog
          shift={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setEditing(null);
            setNotice(t('shifts.saved'));
            shifts.reload();
          }}
        />
      ) : null}
    </>
  );
}

const SHIFT_FIELDS = ['code', 'name_ar', 'name_en', 'start_time', 'end_time', 'grace_minutes', 'work_days'] as const;

/** Create or edit a shift. Editing applies to past days too (backend D5) — said in the dialog. */
export function ShiftDialog({ shift, onClose, onSaved }: { shift: Shift | null; onClose: () => void; onSaved: () => void }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<ShiftFormValues>(shift ? shiftToForm(shift) : EMPTY_SHIFT_FORM);
  const [errors, setErrors] = useState<Errors<ShiftFormField>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  function set<K extends keyof ShiftFormValues>(field: K, value: ShiftFormValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  async function submit(): Promise<boolean> {
    const found = validateShiftForm(values, { editing: shift !== null });
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      shift ? timeApi.updateShift(client, shift.id, toShiftDetails(values)) : timeApi.createShift(client, toShiftInput(values)),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved();
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, SHIFT_FIELDS);
    setErrors(server);
    setFailure(Object.keys(server).length > 0 ? null : outcome.failure);
    return Object.keys(server).length > 0;
  }

  const error = (field: ShiftFormField) => (errors[field] ? t(errors[field]!) : undefined);
  const overnight = isOvernight(values.start_time, values.end_time);

  return (
    <FormDialog
      title={shift ? t('shifts.editTitle') : t('shifts.addTitle')}
      description={shift ? t('shifts.editDescription') : t('shifts.addDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      {shift ? null : (
        <Field label={t('shifts.field.code')} required hint={t('shifts.field.codeHint')} error={error('code')}>
          {(control) => (
            <Input
              {...control}
              name="code"
              dir="ltr"
              autoCapitalize="characters"
              value={values.code}
              onChange={(event) => set('code', event.target.value.toUpperCase())}
            />
          )}
        </Field>
      )}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('shifts.field.name_ar')} required error={error('name_ar')}>
          {(control) => (
            <Input {...control} name="name_ar" dir="rtl" value={values.name_ar} onChange={(event) => set('name_ar', event.target.value)} />
          )}
        </Field>
        <Field label={t('shifts.field.name_en')} required error={error('name_en')}>
          {(control) => (
            <Input {...control} name="name_en" dir="ltr" value={values.name_en} onChange={(event) => set('name_en', event.target.value)} />
          )}
        </Field>
        <Field label={t('shifts.field.start_time')} required error={error('start_time')}>
          {(control) => (
            <Input
              {...control}
              name="start_time"
              type="time"
              dir="ltr"
              value={values.start_time}
              onChange={(event) => set('start_time', event.target.value)}
            />
          )}
        </Field>
        <Field
          label={t('shifts.field.end_time')}
          required
          hint={overnight ? t('shifts.overnightHint') : undefined}
          error={error('end_time')}
        >
          {(control) => (
            <Input
              {...control}
              name="end_time"
              type="time"
              dir="ltr"
              value={values.end_time}
              onChange={(event) => set('end_time', event.target.value)}
            />
          )}
        </Field>
        <Field
          label={t('shifts.field.grace_minutes')}
          required
          hint={t('shifts.field.graceHint', { max: GRACE_MAX })}
          error={error('grace_minutes')}
        >
          {(control) => (
            <Input
              {...control}
              name="grace_minutes"
              inputMode="numeric"
              dir="ltr"
              value={values.grace_minutes}
              onChange={(event) => set('grace_minutes', event.target.value)}
            />
          )}
        </Field>
      </div>
      <fieldset className="flex flex-col gap-2" aria-describedby={errors.work_days ? 'shift-work-days-error' : undefined}>
        <legend className="mb-1 text-sm font-medium">
          {t('shifts.field.work_days')}
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        </legend>
        <div className="flex flex-wrap gap-x-4 gap-y-1">
          {ISO_WEEK_ORDER.map((day) => (
            <CheckboxField
              key={day}
              name={`work_day_${day}`}
              label={t(`weekday.${day}`)}
              checked={values.work_days.includes(day)}
              onChange={(checked) =>
                set('work_days', checked ? [...values.work_days, day] : values.work_days.filter((value) => value !== day))
              }
            />
          ))}
        </div>
        {errors.work_days ? (
          <p id="shift-work-days-error" className="text-xs font-medium text-danger-fg">
            {error('work_days')}
          </p>
        ) : null}
      </fieldset>
      <div className="flex flex-col gap-1">
        <CheckboxField name="is_default" label={t('shifts.field.is_default')} checked={values.is_default} onChange={(v) => set('is_default', v)} />
        <p className="text-xs text-muted-foreground">{t('shifts.field.defaultHint')}</p>
        <CheckboxField name="active" label={t('shifts.field.active')} checked={values.active} onChange={(v) => set('active', v)} />
      </div>
    </FormDialog>
  );
}

// --- assignments ---------------------------------------------------------------------------------

function AssignmentsView() {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const shifts = useShifts();
  const directory = useEmployeeDirectory();
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const [shiftFilter, setShiftFilter] = useState('');
  const list = useApiLoad(() => timeApi.listAssignments(client, { shift_id: shiftFilter || undefined }), [client, shiftFilter]);
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<ShiftAssignment | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const canManage = permissions.can(PERMISSION.timeShiftManage);
  const unitList = units.state.status === 'ready' ? units.state.data.items : [];

  const target = (assignment: ShiftAssignment) => {
    if (assignment.employee_id) return directory.name(assignment.employee_id) || t('common.unknownEmployee');
    const unit = unitList.find((candidate) => candidate.id === assignment.org_unit_id);
    return unit ? t('assign.unitTarget', { name: pick(unit.name_ar, unit.name_en) }) : t('assign.unknownUnit');
  };

  return (
    <>
      <div className="mb-4 flex flex-wrap items-end justify-between gap-4">
        <div className="w-full max-w-xs">
          <Field label={t('assign.filterShift')}>
            {(control) => (
              <Select {...control} name="shift_id" value={shiftFilter} onChange={(event) => setShiftFilter(event.target.value)}>
                <option value="">{t('assign.allShifts')}</option>
                {shifts.list.map((shift) => (
                  <option key={shift.id} value={shift.id}>
                    {pick(shift.name_ar, shift.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </div>
        {canManage ? (
          <Button type="button" onClick={() => setAdding(true)} disabled={shifts.list.length === 0}>
            <PlusIcon aria-hidden="true" />
            {t('assign.add')}
          </Button>
        ) : null}
      </div>
      <p className="mb-4 text-sm text-muted-foreground">{t('assign.rule')}</p>
      <Notice text={notice} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.state.data.items.length === 0 ? (
        <EmptyState icon={CalendarClockIcon} title={t('assign.emptyTitle')} description={t('assign.empty')} />
      ) : (
        <TableRegion label={t('assign.caption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('assign.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={timeThClasses}>{t('assign.col.target')}</th>
                <th scope="col" className={timeThClasses}>{t('assign.col.shift')}</th>
                <th scope="col" className={timeThClasses}>{t('assign.col.from')}</th>
                <th scope="col" className={timeThClasses}>{t('assign.col.to')}</th>
                {canManage ? <th scope="col" className={timeThClasses}>{t('shifts.col.actions')}</th> : null}
              </tr>
            </thead>
            <tbody>
              {list.state.data.items.map((assignment) => (
                <tr key={assignment.id} className="border-t border-border">
                  <th scope="row" className={timeThClasses}>
                    {target(assignment)}
                  </th>
                  <td className={timeTdClasses}>{shifts.name(assignment.shift_id)}</td>
                  <td className={timeTdClasses}>{dates.civil(assignment.effective_from)}</td>
                  <td className={timeTdClasses}>{assignment.effective_to ? dates.civil(assignment.effective_to) : <NotSet />}</td>
                  {canManage ? (
                    <td className={timeTdClasses}>
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        onClick={() => setRemoving(assignment)}
                        aria-label={t('assign.removeRow', { name: target(assignment) })}
                      >
                        <Trash2Icon aria-hidden="true" />
                        {t('assign.remove')}
                      </Button>
                    </td>
                  ) : null}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      {adding ? (
        <AssignmentDialog
          shifts={shifts.list.filter((shift) => shift.active)}
          directory={directory}
          units={unitList.map((unit) => ({ id: unit.id, name: pick(unit.name_ar, unit.name_en) }))}
          onClose={() => setAdding(false)}
          onSaved={() => {
            setAdding(false);
            setNotice(t('assign.saved'));
            list.reload();
          }}
        />
      ) : null}
      {removing ? (
        <RemoveAssignmentDialog
          assignment={removing}
          label={target(removing)}
          onClose={() => setRemoving(null)}
          onRemoved={() => {
            setRemoving(null);
            setNotice(t('assign.removed'));
            list.reload();
          }}
        />
      ) : null}
    </>
  );
}

type AssignmentForm = { kind: 'employee' | 'unit'; employee_id: string; org_unit_id: string; shift_id: string; effective_from: string; effective_to: string };
type AssignmentField = 'employee_id' | 'org_unit_id' | 'shift_id' | 'effective_from' | 'effective_to';
const ASSIGNMENT_FIELDS = ['employee_id', 'org_unit_id', 'shift_id', 'effective_from', 'effective_to'] as const;

function AssignmentDialog({
  shifts,
  directory,
  units,
  onClose,
  onSaved,
}: {
  shifts: readonly Shift[];
  directory: ReturnType<typeof useEmployeeDirectory>;
  units: ReadonlyArray<{ id: string; name: string }>;
  onClose: () => void;
  onSaved: () => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<AssignmentForm>({
    kind: 'employee',
    employee_id: '',
    org_unit_id: '',
    shift_id: shifts.length === 1 ? shifts[0]!.id : '',
    effective_from: today,
    effective_to: '',
  });
  const [errors, setErrors] = useState<Errors<AssignmentField>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  function set<K extends keyof AssignmentForm>(field: K, value: AssignmentForm[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  async function submit(): Promise<boolean> {
    const found: Errors<AssignmentField> = {};
    if (values.kind === 'employee' && !values.employee_id) found.employee_id = 'time:form.required';
    if (values.kind === 'unit' && !values.org_unit_id) found.org_unit_id = 'time:form.required';
    if (!values.shift_id) found.shift_id = 'time:form.required';
    if (!values.effective_from) found.effective_from = 'time:form.required';
    if (values.effective_to && values.effective_to < values.effective_from) found.effective_to = 'time:error.BEFORE_EFFECTIVE_FROM';
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      timeApi.createAssignment(client, {
        shift_id: values.shift_id,
        effective_from: values.effective_from,
        effective_to: values.effective_to || null,
        employee_id: values.kind === 'employee' ? values.employee_id : null,
        org_unit_id: values.kind === 'unit' ? values.org_unit_id : null,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved();
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, ASSIGNMENT_FIELDS);
    setErrors(server);
    setFailure(Object.keys(server).length > 0 ? null : outcome.failure);
    return Object.keys(server).length > 0;
  }

  const error = (field: AssignmentField) => (errors[field] ? t(errors[field]!) : undefined);

  return (
    <FormDialog
      title={t('assign.addTitle')}
      description={t('assign.addDescription')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t('assign.field.kind')}</legend>
        <div className="flex flex-wrap gap-4">
          {(['employee', 'unit'] as const).map((kind) => (
            <label key={kind} className="inline-flex items-center gap-2 text-sm">
              <input
                type="radio"
                name="kind"
                value={kind}
                checked={values.kind === kind}
                onChange={() => set('kind', kind)}
                className="size-4 accent-primary"
              />
              {t(`assign.kind.${kind}`)}
            </label>
          ))}
        </div>
      </fieldset>
      {values.kind === 'employee' ? (
        <Field label={t('assign.field.employee')} required error={error('employee_id')}>
          {(control) => (
            <EmployeeSelect
              control={control}
              employees={directory.list}
              value={values.employee_id}
              onChange={(id) => set('employee_id', id)}
              placeholder={t('common.chooseEmployee')}
            />
          )}
        </Field>
      ) : (
        <Field label={t('assign.field.unit')} required hint={t('assign.field.unitHint')} error={error('org_unit_id')}>
          {(control) => (
            <Select {...control} name="org_unit_id" value={values.org_unit_id} onChange={(event) => set('org_unit_id', event.target.value)}>
              <option value="">{t('assign.chooseUnit')}</option>
              {units.map((unit) => (
                <option key={unit.id} value={unit.id}>
                  {unit.name}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field label={t('assign.field.shift')} required error={error('shift_id')}>
        {(control) => (
          <Select {...control} name="shift_id" value={values.shift_id} onChange={(event) => set('shift_id', event.target.value)}>
            <option value="">{t('assign.chooseShift')}</option>
            {shifts.map((shift) => (
              <option key={shift.id} value={shift.id}>
                {pick(shift.name_ar, shift.name_en)} ({shift.start_time}–{shift.end_time})
              </option>
            ))}
          </Select>
        )}
      </Field>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('assign.field.from')} required error={error('effective_from')}>
          {(control) => (
            <Input
              {...control}
              name="effective_from"
              type="date"
              dir="ltr"
              value={values.effective_from}
              onChange={(event) => set('effective_from', event.target.value)}
            />
          )}
        </Field>
        <Field label={t('assign.field.to')} hint={t('assign.field.toHint')} error={error('effective_to')}>
          {(control) => (
            <Input
              {...control}
              name="effective_to"
              type="date"
              dir="ltr"
              value={values.effective_to}
              onChange={(event) => set('effective_to', event.target.value)}
            />
          )}
        </Field>
      </div>
    </FormDialog>
  );
}

function RemoveAssignmentDialog({
  assignment,
  label,
  onClose,
  onRemoved,
}: {
  assignment: ShiftAssignment;
  label: string;
  onClose: () => void;
  onRemoved: () => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    setSaving(true);
    setFailure(null);
    // 204 has no body: the outcome is read from the status only.
    try {
      const result = await timeApi.deleteAssignment(client, assignment.id);
      setSaving(false);
      if (result.response.ok) onRemoved();
      else setFailure(failureFromResponse(result.response, result.error));
    } catch {
      setSaving(false);
      setFailure(NETWORK_FAILURE);
    }
    return false;
  }

  return (
    <FormDialog
      title={t('assign.removeTitle')}
      description={t('assign.removeDescription', { name: label })}
      saving={saving}
      failure={null}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('assign.remove')}
      submitVariant="destructive"
    >
      {failure ? <SaveFailureMessage failure={failure} /> : null}
    </FormDialog>
  );
}
