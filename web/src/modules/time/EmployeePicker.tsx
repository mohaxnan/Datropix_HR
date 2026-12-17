import { Field } from '@/components/ui/field';
import { EmployeeSelect, useEmployeeDirectory } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** HR / managers: whose page. Hidden when the people list is not readable (403): own page only. */
export function EmployeePicker({
  value,
  myId,
  myself,
  onChange,
}: {
  value: string;
  myId: string | null;
  /** How the caller's own page is called in the list. */
  myself: string;
  onChange: (id: string) => void;
}) {
  const { t } = useTimeTranslation();
  const directory = useEmployeeDirectory();
  if (directory.people.state.status !== 'ready' || directory.list.length === 0) return null;
  return (
    <div className="mb-4 max-w-md">
      <Field label={t('calendar.employee')}>
        {(control) => (
          <EmployeeSelect
            control={control}
            employees={directory.list}
            value={value}
            onChange={onChange}
            placeholder={myId ? myself : t('common.chooseEmployee')}
            name="employee"
          />
        )}
      </Field>
    </div>
  );
}
