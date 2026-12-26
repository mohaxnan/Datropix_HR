import { CalendarClockIcon } from 'lucide-react';
import { useMemo, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi } from '@/lib/apiResult';
import { FilePart, PartState } from '../file/fileUi';
import { FormDialog } from '../FormDialog';
import { PEOPLE_PATHS } from '../paths';
import type { Employee } from '../peopleTypes';
import { DetailList, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { ChangeCard } from './ChangeCard';
import { type EmploymentChange, type EmploymentChangeList, jobApi } from './jobApi';
import { JobChangeDialog } from './JobChangeDialog';
import { wholeRefusal } from './jobForm';
import { useJobNames } from './useJobNames';

/** The managers a list of changes names. */
export function managersOf(changes: readonly EmploymentChange[]): Array<string | null> {
  return changes.flatMap(({ changes: moved }) =>
    moved.flatMap((change) => (change.field === 'MANAGER' ? [change.before, change.after] : [])),
  );
}

/** Where he works today, what is coming, and what was changed or refused before. */
export function JobTab({
  employee,
  mayWrite,
  mayChangePapers,
  state,
  reload,
}: {
  employee: Employee;
  mayWrite: boolean;
  /** Not in his own file. */
  mayChangePapers: boolean;
  state: LoadState<EmploymentChangeList>;
  reload: () => void;
}) {
  // Kept here: the parts below go away while the list loads again.
  const [notice, setNotice] = useState<string | null>(null);
  return (
    <PartState state={state} reload={reload}>
      {(data) => (
        <JobParts
          employee={employee}
          mayWrite={mayWrite}
          papers={{ mayChange: mayChangePapers, onClosed: reload }}
          data={data}
          notice={notice}
          onDone={(message) => {
            setNotice(message);
            reload();
          }}
        />
      )}
    </PartState>
  );
}

function JobParts({
  employee,
  mayWrite,
  papers,
  data,
  notice,
  onDone,
}: {
  employee: Employee;
  mayWrite: boolean;
  papers: { mayChange: boolean; onClosed: () => void };
  data: EmploymentChangeList;
  notice: string | null;
  onDone: (message: string) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const { current, items } = data;
  const managers = useMemo(() => [current.manager_id, ...managersOf(items)], [current.manager_id, items]);
  const names = useJobNames(managers);
  const [changing, setChanging] = useState(false);
  const [cancelling, setCancelling] = useState<EmploymentChange | null>(null);
  // The list comes earliest last; what is coming reads better in the order it happens.
  const coming = items.filter((change) => change.status === 'SCHEDULED').toReversed();
  const earlier = items.filter((change) => change.status !== 'SCHEDULED');
  const entity = names.lookups.entity(employee.legal_entity_id);
  const shown = (field: 'ORG_UNIT' | 'POSITION' | 'WORK_LOCATION' | 'BUSINESS_UNIT' | 'GRADE', id: string | null | undefined) =>
    id ? names.name(field, id) : null;
  const mayChange = mayWrite && employee.status === 'ACTIVE';
  const done = (message: string) => {
    setChanging(false);
    setCancelling(null);
    onDone(message);
  };

  return (
    <div className="flex flex-col gap-4">
      <FilePart
        title={t('job.today')}
        notice={notice}
        action={
          mayChange ? (
            <Button variant="outline" size="sm" onClick={() => setChanging(true)}>
              <CalendarClockIcon aria-hidden="true" />
              {t('job.change.action')}
            </Button>
          ) : null
        }
      >
        <DetailList
          items={[
            { label: t('profile.field.orgUnit'), value: shown('ORG_UNIT', current.org_unit_id) },
            { label: t('profile.field.position'), value: shown('POSITION', current.position_id) },
            {
              label: t('profile.field.manager'),
              value: current.manager_id ? (
                <Link
                  href={PEOPLE_PATHS.employee(current.manager_id)}
                  className="rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                >
                  {names.name('MANAGER', current.manager_id)}
                </Link>
              ) : null,
            },
            { label: t('job.field.WORK_LOCATION'), value: shown('WORK_LOCATION', current.work_location_id) },
            { label: t('job.field.BUSINESS_UNIT'), value: shown('BUSINESS_UNIT', current.business_unit_id) },
            { label: t('job.field.GRADE'), value: shown('GRADE', current.grade_id) },
            { label: t('profile.field.legalEntity'), value: entity ? pick(entity.name_ar, entity.name_en) : null },
          ]}
        />
      </FilePart>
      <FilePart title={t('job.coming.title')}>
        {coming.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('job.coming.none')}</p>
        ) : (
          <ul className="flex flex-col gap-3">
            {coming.map((change) => (
              <ChangeCard
                key={change.id}
                change={change}
                name={names.name}
                papers={papers}
                onCancel={mayWrite ? () => setCancelling(change) : undefined}
              />
            ))}
          </ul>
        )}
      </FilePart>
      <FilePart title={t('job.earlier.title')} description={t('job.earlier.about')}>
        {earlier.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('job.earlier.none')}</p>
        ) : (
          <ul className="flex flex-col gap-3">
            {earlier.map((change) => (
              <ChangeCard key={change.id} change={change} name={names.name} papers={papers} />
            ))}
          </ul>
        )}
      </FilePart>
      {changing ? (
        <JobChangeDialog
          employee={{ id: employee.id, hire_date: employee.hire_date, name: pick(employee.full_name_ar, employee.full_name_en) }}
          current={current}
          names={names}
          onClose={() => setChanging(false)}
          onSaved={(saved) => done(t(saved.status === 'SCHEDULED' ? 'job.change.scheduled' : 'job.change.done'))}
        />
      ) : null}
      {cancelling ? (
        <CancelChangeDialog
          change={cancelling}
          onClose={() => setCancelling(null)}
          onCancelled={() => done(t('job.cancel.done'))}
        />
      ) : null}
    </div>
  );
}

/** Asks once; the change stays in the list as cancelled. */
export function CancelChangeDialog({
  change,
  onClose,
  onCancelled,
}: {
  change: EmploymentChange;
  onClose: () => void;
  onCancelled: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const refusal = wholeRefusal(failure?.details ?? []);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => jobApi.cancelChange(client, change.employee.id, change.id));
    setSaving(false);
    if (outcome.ok) onCancelled();
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t('job.cancel.title')}
      description={t('job.cancel.description', { name: pick(change.employee.full_name_ar, change.employee.full_name_en) })}
      saving={saving}
      failure={refusal ? null : failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('job.cancel.confirm')}
      submitVariant="destructive"
      cancelLabel={t('job.cancel.keep')}
    >
      {refusal ? (
        <p role="alert" className="text-sm font-medium text-danger-fg">
          {t(refusal)}
        </p>
      ) : null}
    </FormDialog>
  );
}
