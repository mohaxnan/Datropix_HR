import { useEffect, useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { monthOf } from '@/modules/leave/leaveModel';
import { peopleApi } from '@/modules/people/peopleApi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { isMonth } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { payGroupsApi } from './payGroupsApi';
import { type PayGroup, placeRefusal } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';

/** How many employees the list offers at once; the search reaches the others. */
export const PLACE_LIST_SIZE = 50;
const SEARCH_DELAY_MS = 300;

/**
 * An employee is paid by this group from a month on (T-0250 S1, `placePayGroupMember`). The server refuses a month
 * that a run of his old or new group covers already (409 MONTH_OPENED): the sentence names that month.
 */
export function PlaceMemberDialog({
  group,
  entity,
  onClose,
  onPlaced,
}: {
  group: PayGroup;
  /** The name of the group's legal entity: only its employees are offered. */
  entity: string;
  onClose: () => void;
  /** With the sentence that says what was done. */
  onPlaced: (message: string) => void;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const monthLabel = useMonthLabel();
  const pick = usePick();
  const groupName = useGroupName();
  const [typed, setTyped] = useState('');
  const [search, setSearch] = useState('');
  const [employeeId, setEmployeeId] = useState('');
  const [month, setMonth] = useState(() => monthOf(today));
  const [errors, setErrors] = useState<{ employee?: string; month?: string }>({});
  /** The month a run opened already, as the server named it. */
  const [opened, setOpened] = useState<string | null>(null);
  const [refusedOff, setRefusedOff] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  // The list is asked for when the typing pauses, not at every letter.
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [typed]);

  const people = useApiLoad(
    () => peopleApi.listEmployees(client, { legal_entity_id: group.legal_entity_id, q: search || undefined, limit: PLACE_LIST_SIZE }),
    [client, group.legal_entity_id, search],
  );
  const found = people.state.status === 'ready' ? people.state.data.items : [];
  // Somebody chosen before the search changed is no longer in the list: nobody is sent by mistake.
  const chosen = found.find((employee) => employee.id === employeeId);
  const label = (employee: (typeof found)[number]) => `${pick(employee.full_name_ar, employee.full_name_en)} · ${employee.employee_code}`;

  async function submit() {
    const next: typeof errors = {};
    if (!chosen) next.employee = 'groups.place.err.employeeRequired';
    if (!isMonth(month)) next.month = 'groups.place.err.monthRequired';
    setErrors(next);
    setOpened(null);
    setRefusedOff(false);
    if (!chosen || next.month) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => payGroupsApi.place(client, group.id, { employee_id: chosen.id, from_month: month }));
    if (outcome.ok) {
      onPlaced(t('groups.done.placed', { group: groupName(group), employee: label(chosen), month: monthLabel(outcome.data.from_month) }));
      return false;
    }
    setSaving(false);
    const refusal = placeRefusal(outcome.failure);
    if (refusal?.code === 'MONTH_OPENED') {
      setOpened(refusal.month);
      setErrors({ month: refusal.month ? 'groups.place.err.MONTH_OPENED' : 'groups.place.err.monthOpenedNoMonth' });
      return true;
    }
    if (refusal?.code === 'ALREADY_IN_GROUP' || refusal?.code === 'NOT_IN_LEGAL_ENTITY') {
      setErrors({ employee: `groups.place.err.${refusal.code}` });
      return true;
    }
    if (refusal?.code === 'GROUP_OFF') {
      setRefusedOff(true);
      return false;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('groups.place.title', { name: groupName(group) })}
      description={t('groups.place.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('groups.place.submit')}
      submitDisabled={people.state.status === 'failed'}
    >
      {refusedOff ? (
        <InlineMessage tone="danger" role="alert">
          {t('groups.place.err.GROUP_OFF')}
        </InlineMessage>
      ) : null}
      <Field label={t('groups.place.search')} hint={t('groups.place.searchHint', { entity })}>
        {(control) => <Input {...control} type="search" value={typed} onChange={(event) => setTyped(event.target.value)} />}
      </Field>
      {people.state.status === 'failed' ? (
        <InlineMessage tone="danger" role="alert">
          {t(people.state.failure.kind === 'denied' ? 'groups.place.peopleDenied' : 'groups.place.peopleFailed')}
        </InlineMessage>
      ) : (
        <Field
          label={t('groups.place.employee')}
          required
          error={errors.employee ? t(errors.employee) : undefined}
          hint={
            people.state.status === 'ready'
              ? found.length === 0
                ? t('groups.place.none')
                : people.state.data.page.has_more
                  ? t('groups.place.more', { n: found.length })
                  : undefined
              : undefined
          }
        >
          {(control) => (
            <Select
              {...control}
              name="employee_id"
              value={chosen?.id ?? ''}
              disabled={people.state.status === 'loading'}
              onChange={(event) => {
                setEmployeeId(event.target.value);
                setErrors((before) => ({ ...before, employee: undefined }));
              }}
            >
              <option value="">{t(people.state.status === 'loading' ? 'groups.place.loading' : 'groups.place.pickEmployee')}</option>
              {found.map((employee) => (
                <option key={employee.id} value={employee.id}>
                  {label(employee)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      <Field
        label={t('groups.place.month')}
        required
        hint={t('groups.place.monthHint')}
        error={errors.month ? t(errors.month, { month: opened ? monthLabel(opened) : '' }) : undefined}
      >
        {(control) => (
          <Input
            {...control}
            type="month"
            value={month}
            onChange={(event) => {
              setMonth(event.target.value);
              setErrors((before) => ({ ...before, month: undefined }));
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
