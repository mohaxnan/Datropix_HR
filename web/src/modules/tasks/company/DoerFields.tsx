import { useMemo } from 'react';
import { Field, Select } from '@/components/ui/field';
import { PersonField, RoleField, asMember } from '../admin/LineFields';
import type { TaskMember } from '../tasksTypes';
import { useTaskDirectory } from '../useTaskDirectory';
import type { DoerDraft, Errors } from './companyTasks';
import { useCompanyTasksWords } from './useCompanyTasksWords';

/** Who does the task: one person, or whoever holds a role. */
export function DoerFields({
  value,
  onChange,
  errors,
  current,
}: {
  value: DoerDraft;
  onChange: (value: DoerDraft) => void;
  errors: Errors;
  /** Who does it now: he keeps his name also when he has left and is not in the list any more. */
  current?: TaskMember | null;
}) {
  const { t, error } = useCompanyTasksWords();
  const directory = useTaskDirectory();
  const { members } = directory;
  const people = useMemo(
    () => (current && members && !members.some((member) => member.membership_id === current.membership_id) ? [asMember(current), ...members] : members),
    [current, members],
  );
  return (
    <>
      <Field label={t('form.kind')} hint={value.kind === 'NONE' ? t('form.kind_hint') : undefined}>
        {(control) => (
          <Select {...control} name="doer-kind" value={value.kind} onChange={(event) => onChange({ ...value, kind: event.target.value as DoerDraft['kind'] })}>
            {(['NONE', 'PERSON', 'ROLE'] as const).map((kind) => (
              <option key={kind} value={kind}>
                {t(`form.kind_${kind}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {value.kind === 'NONE' ? null : value.kind === 'PERSON' ? (
        <PersonField name="doer-person" value={value.person} onChange={(person) => onChange({ ...value, person })} members={people} error={error(errors['assignee.membership_id'])} />
      ) : (
        <RoleField
          name="doer-role"
          label={t('form.role')}
          emptyLabel={t('form.role_pick')}
          value={value.role}
          onChange={(role) => onChange({ ...value, role })}
          directory={directory}
          error={error(errors['assignee.role_id'])}
          required
        />
      )}
    </>
  );
}
