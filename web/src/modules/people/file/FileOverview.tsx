import {
  BriefcaseIcon,
  ChevronLeftIcon,
  CircleCheckIcon,
  FileTextIcon,
  GraduationCapIcon,
  HistoryIcon,
  type LucideIcon,
  NetworkIcon,
  PackageIcon,
  ScaleIcon,
  UserIcon,
  WalletIcon,
} from 'lucide-react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { peopleApi } from '../peopleApi';
import { PEOPLE_PATHS } from '../paths';
import type { Employee } from '../peopleTypes';
import { usePeopleTranslation } from '../usePeopleTranslation';
import type { EmploymentChangeList } from '../job/jobApi';
import { JobGlance } from '../job/JobGlance';
import type { EmployeeContact, Qualification } from './fileApi';
import { FilePart } from './fileUi';

const SECTIONS = [
  { key: 'personal', icon: UserIcon },
  { key: 'job', icon: NetworkIcon },
  { key: 'qualifications', icon: GraduationCapIcon },
  { key: 'documents', icon: FileTextIcon },
  { key: 'contract', icon: BriefcaseIcon },
  { key: 'pay', icon: WalletIcon },
  { key: 'custody', icon: PackageIcon },
  { key: 'discipline', icon: ScaleIcon },
  { key: 'history', icon: HistoryIcon },
] as const satisfies ReadonlyArray<{ key: string; icon: LucideIcon }>;

/** A section of the file the summary leads to (each one is a tab). */
export type FileSection = (typeof SECTIONS)[number]['key'];

/** One thing not filled in, and where it is filled in. */
type Missing = { key: string } & ({ contact: true } | { section: FileSection } | { form: true });

const FORM_FIELDS = ['mobile', 'birth_date', 'iban'] as const;
const JOB_PLACES = ['org_unit_id', 'position_id', 'work_location_id'] as const;
const isEmpty = (state: LoadState<{ items: readonly unknown[] }>) => state.status === 'ready' && state.data.items.length === 0;

/**
 * The first tab of the file: what is still missing, and everything the file holds in plain words, so
 * nobody has to know which tab a thing is in. Private parts are only named here, never opened.
 */
export function FileOverview({
  employee,
  mayWrite,
  contact,
  job,
  qualifications,
  onOpen,
  onAddContact,
}: {
  employee: Employee;
  mayWrite: boolean;
  contact: LoadState<EmployeeContact>;
  job: LoadState<EmploymentChangeList>;
  qualifications: LoadState<{ items: Qualification[] }>;
  onOpen: (section: FileSection) => void;
  onAddContact: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state: documents } = useApiLoad(() => peopleApi.listDocuments(client, employee.id), [client, employee.id]);
  const { state: contracts } = useApiLoad(() => peopleApi.listContracts(client, employee.id), [client, employee.id]);
  const loads = [contact, job, qualifications, documents, contracts];

  const missing: Missing[] = [];
  if (contact.status === 'ready' && !contact.data.work_email && !contact.data.work_phone) missing.push({ key: 'contact', contact: true });
  for (const field of FORM_FIELDS) if (!employee[field]) missing.push({ key: field, form: true });
  if (job.status === 'ready') {
    for (const field of JOB_PLACES) if (!job.data.current[field]) missing.push({ key: field, section: 'job' });
  }
  if (isEmpty(contracts)) missing.push({ key: 'contract', section: 'contract' });
  if (isEmpty(documents)) missing.push({ key: 'documents', section: 'documents' });
  if (isEmpty(qualifications)) missing.push({ key: 'qualifications', section: 'qualifications' });

  const action = (item: Missing) => {
    // Whoever has left is not moved any more.
    if ('section' in item && item.section === 'job' && employee.status !== 'ACTIVE') return null;
    const name = t(`file.missing.item.${item.key}`);
    const label = (
      <>
        {t('file.missing.add')} <span className="sr-only">{name}</span>
      </>
    );
    if ('form' in item) {
      return (
        <Button asChild variant="outline" size="sm">
          <Link href={PEOPLE_PATHS.editEmployee(employee.id)}>{label}</Link>
        </Button>
      );
    }
    return (
      <Button variant="outline" size="sm" onClick={() => ('section' in item ? onOpen(item.section) : onAddContact())}>
        {label}
      </Button>
    );
  };

  return (
    <div className="flex flex-col gap-6">
      {job.status === 'ready' ? <JobGlance data={job.data} onOpen={() => onOpen('job')} /> : null}
      <FilePart title={t('file.missing.title')}>
        {loads.some((load) => load.status === 'loading') ? (
          <LoadingState lines={2} />
        ) : (
          <>
            {missing.length > 0 ? (
              <ul className="grid grid-cols-1 gap-x-8 sm:grid-cols-2">
                {missing.map((item) => (
                  <li key={item.key} className="flex min-h-12 items-center justify-between gap-3 border-b border-border py-1.5 text-sm">
                    {t(`file.missing.item.${item.key}`)}
                    {mayWrite ? action(item) : null}
                  </li>
                ))}
              </ul>
            ) : (
              <p className="flex items-center gap-2 text-sm">
                <CircleCheckIcon className="size-4 text-success-fg" aria-hidden="true" />
                {t('file.missing.none')}
              </p>
            )}
            {loads.some((load) => load.status === 'failed') ? (
              <p className="text-sm text-muted-foreground">{t('file.missing.unchecked')}</p>
            ) : null}
            <p className="text-xs text-muted-foreground">{t('file.missing.private')}</p>
          </>
        )}
      </FilePart>
      <section aria-labelledby="file-contents" className="flex flex-col gap-3">
        <h2 id="file-contents" className="text-base font-semibold">
          {t('file.contents.title')}
        </h2>
        <ul className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {SECTIONS.map(({ key, icon: Icon }) => (
            <li key={key} className="flex">
              <button
                type="button"
                onClick={() => onOpen(key)}
                className={cn(
                  'flex w-full items-start gap-3 rounded-card border border-border bg-card p-4 text-start transition-colors hover:bg-accent',
                  focusRingClasses,
                )}
              >
                <Icon className="mt-0.5 size-5 shrink-0 text-primary" aria-hidden="true" />
                <span className="flex min-w-0 grow flex-col gap-1">
                  <span className="text-sm font-medium">{t(`profile.tab.${key}`)}</span>{' '}
                  <span className="text-xs text-muted-foreground">{t(`file.contents.${key}`)}</span>
                </span>
                <ChevronLeftIcon className="mt-0.5 size-4 shrink-0 text-muted-foreground ltr:rotate-180" aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}
