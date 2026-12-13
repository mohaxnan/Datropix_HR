import { CalendarClockIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, NETWORK_FAILURE, callApi, failureFromResponse, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, NotSet, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { peopleApi } from '@/modules/people/peopleApi';
import { type Errors, serverFieldErrors } from './timeModel';
import { timeApi } from './timeApi';
import type { Shift, ShiftAssignment } from './timeTypes';
import { EmployeeSelect, timeTdClasses, timeThClasses, useEmployeeDirectory, useShifts } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

// --- assignments ---------------------------------------------------------------------------------

/**
 * The assignment log under «أنماط الدوام» (legacy T-0120 endpoints, still in the contract): who works which
 * pattern from when, for employees and org units. New schedules are made in the roster (T-0144w).
 */
export function LegacyAssignmentsView() {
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
