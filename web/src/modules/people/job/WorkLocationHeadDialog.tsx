import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { FormDialog } from '../FormDialog';
import { type OrgHeadErrors, orgHeadServerErrors, validateOrgHead } from '../orgForms';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type WorkLocation, jobApi } from './jobApi';
import { chooseLocationHead, isStaleVersion, locationHeadChanged, locationHeadValues, toLocationHeadInput } from './jobForm';

/**
 * Set or clear the manager of a place (T-0236): the approval step «branch manager» goes to him. Only active
 * employees of this company are offered; the save names the version that was read, so a place someone else
 * changed meanwhile is never overwritten (409 STALE_VERSION → reload).
 */
export function WorkLocationHeadDialog({
  location,
  onClose,
  onSaved,
  onStale,
}: {
  location: WorkLocation;
  onClose: () => void;
  onSaved: (saved: WorkLocation) => void;
  /** The place changed on the server: close and read the list again. */
  onStale: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const [head, setHead] = useState(() => locationHeadValues(location));
  const [errors, setErrors] = useState<OrgHeadErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [stale, setStale] = useState(false);

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateOrgHead(head, today);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    if (!locationHeadChanged(location, head)) {
      onClose();
      return false;
    }
    setSaving(true);
    const outcome = await callApi(() => jobApi.setWorkLocationHead(client, location.id, toLocationHeadInput(head, location)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    if (isStaleVersion(outcome.failure.details)) {
      setStale(true);
      return false;
    }
    const fieldErrors = orgHeadServerErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  // The recorded manager stays in the list when he left, or when the directory does not reach him.
  const recorded = location.head ?? null;
  const people = recorded && !directory.byId.has(recorded.employee.id) ? [recorded.employee, ...directory.list] : directory.list;
  const issue = recorded?.issue && head.employee_id === recorded.employee.id ? recorded.issue : null;
  const name = pick(location.name_ar, location.name_en);
  return (
    <FormDialog
      title={t('workLocation.head.title', { name })}
      description={t('workLocation.head.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      {stale ? (
        <InlineMessage tone="warning" role="alert">
          {t('workLocation.head.stale')}{' '}
          <Button type="button" size="sm" variant="outline" onClick={onStale}>
            {t('workLocation.head.reload')}
          </Button>
        </InlineMessage>
      ) : null}
      <Field label={t('workLocation.head.field')} hint={t('workLocation.head.hint')} error={errors.employee_id ? t(errors.employee_id) : undefined}>
        {(control) => (
          <EmployeeSelect
            control={control}
            name="head_employee_id"
            employees={people}
            value={head.employee_id}
            onChange={(id) => {
              setHead(chooseLocationHead(location, id, today));
              setErrors({});
            }}
            placeholder={t('workLocation.head.none')}
          />
        )}
      </Field>
      {directory.people.state.status === 'loading' ? (
        <p role="status" className="text-xs text-muted-foreground">
          {t('orgForm.head.loading')}
        </p>
      ) : directory.people.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          {t('orgForm.head.listFailed')}{' '}
          <Button type="button" size="sm" variant="outline" onClick={directory.people.reload}>
            {t('orgForm.head.retry')}
          </Button>
        </InlineMessage>
      ) : directory.truncated ? (
        <p className="text-xs text-muted-foreground">{t('orgForm.head.truncated', { n: directory.list.length })}</p>
      ) : null}
      {issue ? <InlineMessage tone="warning">{t(`workLocation.head.issueHelp.${issue}`)}</InlineMessage> : null}
      {head.employee_id ? (
        <Field label={t('workLocation.head.since')} hint={t('orgForm.hint.head_since')} required error={errors.since ? t(errors.since) : undefined}>
          {(control) => (
            <Input
              {...control}
              type="date"
              name="head_since"
              max={today}
              value={head.since}
              onChange={(event) => {
                setHead({ ...head, since: event.target.value });
                setErrors({});
              }}
            />
          )}
        </Field>
      ) : null}
    </FormDialog>
  );
}
