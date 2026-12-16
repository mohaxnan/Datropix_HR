import { ChevronLeftIcon } from 'lucide-react';
import { useMemo } from 'react';
import { Button } from '@/components/ui/button';
import { useDateFormatters } from '@/lib/date';
import { FilePart } from '../file/fileUi';
import { DetailList } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { MovedFields } from './ChangeCard';
import type { EmploymentChangeList } from './jobApi';
import { JOB_FIELDS } from './jobForm';
import { managersOf } from './JobTab';
import { useJobNames } from './useJobNames';

/** On the summary: his place today and, right beside it, the next change on its way. */
export function JobGlance({ data, onOpen }: { data: EmploymentChangeList; onOpen: () => void }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const coming = data.items.filter((change) => change.status === 'SCHEDULED').toReversed();
  const next = coming[0];
  const names = useJobNames(useMemo(() => [data.current.manager_id, ...managersOf(data.items)], [data]));
  return (
    <FilePart
      title={t('job.glance')}
      action={
        <Button variant="ghost" size="sm" onClick={onOpen}>
          {t('job.details')}
          <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
        </Button>
      }
    >
      <DetailList
        items={JOB_FIELDS.map(({ field, key }) => ({
          label: t(`job.field.${field}`),
          value: data.current[key] ? names.name(field, data.current[key]) : null,
        }))}
      />
      {next ? (
        <div className="flex flex-col gap-1 rounded-input border border-info-border bg-info-bg px-4 py-3 text-info-fg">
          <p className="text-sm font-medium">{t('job.next', { date: dates.civil(next.effective_date) })}</p>
          <MovedFields changes={next.changes} name={names.name} />
          {coming.length > 1 ? <p className="text-xs">{t('job.andMore', { n: coming.length - 1 })}</p> : null}
        </div>
      ) : null}
    </FilePart>
  );
}
