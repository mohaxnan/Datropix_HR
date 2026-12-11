import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { type AdjustValues, type Errors, parseDaysX100, serverFieldErrors, validateAdjust } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { LeaveBalance, LeaveType } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

/** HR: add (or remove, with a minus) days to an ACCRUAL balance — e.g. the opening balance from the old system. */
export function AdjustBalanceDialog({
  employeeId,
  employeeName,
  types,
  onClose,
  onSaved,
}: {
  employeeId: string;
  employeeName: string;
  types: readonly LeaveType[];
  onClose: () => void;
  onSaved: (balance: LeaveBalance) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const adjustable = types.filter((type) => type.balance_rule === 'ACCRUAL');
  const [values, setValues] = useState<AdjustValues>({
    leave_type_code: adjustable.length === 1 ? adjustable[0]!.code : '',
    days: '',
  });
  const [errors, setErrors] = useState<Errors<keyof AdjustValues>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    const found = validateAdjust(values);
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      leaveApi.adjustBalance(client, employeeId, { leave_type_code: values.leave_type_code, days_x100: parseDaysX100(values.days)! }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, ['leave_type_code', 'days_x100'] as const);
    setErrors({ leave_type_code: server.leave_type_code, days: server.days_x100 });
    setFailure(outcome.failure);
    return !!(server.leave_type_code || server.days_x100);
  }

  const error = (field: keyof AdjustValues) => (errors[field] ? t(errors[field]!) : undefined);

  return (
    <FormDialog
      title={t('adjust.title', { name: employeeName })}
      description={t('adjust.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('request.field.leave_type_code')} required error={error('leave_type_code')}>
        {(control) => (
          <Select
            {...control}
            name="leave_type_code"
            value={values.leave_type_code}
            onChange={(event) => setValues((prev) => ({ ...prev, leave_type_code: event.target.value }))}
          >
            <option value="">{t('request.chooseType')}</option>
            {adjustable.map((type) => (
              <option key={type.code} value={type.code}>
                {pick(type.name_ar, type.name_en)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t('adjust.days')} required hint={t('adjust.daysHint')} error={error('days')}>
        {(control) => (
          <Input
            {...control}
            name="days"
            inputMode="decimal"
            dir="ltr"
            autoComplete="off"
            value={values.days}
            onChange={(event) => setValues((prev) => ({ ...prev, days: event.target.value }))}
          />
        )}
      </Field>
    </FormDialog>
  );
}
