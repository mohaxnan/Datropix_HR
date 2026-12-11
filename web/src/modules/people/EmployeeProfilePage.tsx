import { ArrowRightIcon, FileTextIcon, HistoryIcon, PencilIcon, UserXIcon } from 'lucide-react';
import { Tabs } from 'radix-ui';
import { useState } from 'react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import type { Employee } from './peopleTypes';
import { DetailList, EmployeeStatusBadge, ExpiryBadge, Ltr, NotSet, tdClasses, thClasses, useBilingual } from './peopleUi';

const tabTriggerClasses =
  'inline-flex h-(--control-height) shrink-0 items-center border-b-2 border-transparent px-4 text-sm font-medium text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background data-[state=active]:border-primary data-[state=active]:text-foreground';

const TABS = ['personal', 'documents', 'contract', 'history', 'org'] as const;
type Tab = (typeof TABS)[number];

/** `/people/employees/<id>` — one employee's record in tabs; each tab loads on its own. */
export function EmployeeProfilePage({ id }: { id: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick, other, otherLang } = useBilingual();
  const { state, reload } = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  const [tab, setTab] = useState<Tab>('personal');

  const back = (
    <Link
      href={PEOPLE_PATHS.employees}
      className="mb-4 inline-flex items-center gap-1 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
    >
      {/* The arrow points "back" in reading order: right in Arabic, left in English. */}
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('profile.backToList')}
    </Link>
  );

  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') {
    return (
      <>
        {back}
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={UserXIcon} title={t('profile.notFoundTitle')} description={t('profile.notFound')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  const employee = state.data;
  const editButton = can(PERMISSION.employeeUpdate) ? (
    <Button asChild variant="outline">
      <Link href={PEOPLE_PATHS.editEmployee(employee.id)}>
        <PencilIcon aria-hidden="true" />
        {t('common.edit')}
      </Link>
    </Button>
  ) : null;

  return (
    <>
      {back}
      <PageHeader
        title={pick(employee.full_name_ar, employee.full_name_en)}
        subtitle={
          <span className="flex flex-wrap items-center gap-2">
            <bdi lang={otherLang}>{other(employee.full_name_ar, employee.full_name_en)}</bdi>
            <span aria-hidden="true">·</span>
            <Ltr>{employee.employee_code}</Ltr>
            <EmployeeStatusBadge status={employee.status} />
          </span>
        }
        actions={editButton}
      />
      <Tabs.Root value={tab} onValueChange={(value) => setTab(value as Tab)}>
        <Tabs.List aria-label={t('profile.tabs')} className="mb-6 flex gap-1 overflow-x-auto border-b border-border">
          {TABS.map((key) => (
            <Tabs.Trigger key={key} value={key} className={tabTriggerClasses}>
              {t(`profile.tab.${key}`)}
            </Tabs.Trigger>
          ))}
        </Tabs.List>
        <Tabs.Content value="personal" className={cn('rounded-card', focusRingClasses)}>
          <PersonalTab employee={employee} />
        </Tabs.Content>
        <Tabs.Content value="documents" className={cn('rounded-card', focusRingClasses)}>
          <DocumentsTab employeeId={employee.id} />
        </Tabs.Content>
        <Tabs.Content value="contract" className={cn('rounded-card', focusRingClasses)}>
          <ContractTab employeeId={employee.id} />
        </Tabs.Content>
        <Tabs.Content value="history" className={cn('rounded-card', focusRingClasses)}>
          <HistoryTab employeeId={employee.id} />
        </Tabs.Content>
        <Tabs.Content value="org" className={cn('rounded-card', focusRingClasses)}>
          <OrgTab employee={employee} />
        </Tabs.Content>
      </Tabs.Root>
    </>
  );
}

function PersonalTab({ employee }: { employee: Employee }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const regionNames = useRegionNames();
  return (
    <DetailList
      items={[
        { label: t('profile.field.nameAr'), value: <bdi lang="ar">{employee.full_name_ar}</bdi> },
        { label: t('profile.field.nameEn'), value: <bdi lang="en">{employee.full_name_en}</bdi> },
        { label: t('profile.field.gender'), value: t(`gender.${employee.gender}`) },
        { label: t('profile.field.birthDate'), value: employee.birth_date ? dates.recorded(employee.birth_date) : null },
        { label: t('profile.field.nationality'), value: regionNames(employee.nationality) },
        { label: t('profile.field.marital'), value: employee.marital_status ? t(`marital.${employee.marital_status}`) : null },
        { label: t('profile.field.mobile'), value: employee.mobile ? <Ltr>{employee.mobile}</Ltr> : null },
        { label: t('profile.field.email'), value: employee.work_email ? <bdi dir="ltr">{employee.work_email}</bdi> : null },
        { label: t('profile.field.idType'), value: t(`idType.${employee.id_type}`) },
        {
          label: t('profile.field.idNumber'),
          value: <Ltr>{`••••••${employee.id_number_last4}`}</Ltr>,
        },
        {
          label: t('profile.field.iban'),
          value: employee.iban_last4 ? <Ltr>{`SA•• •••• •••• •••• ••${employee.iban_last4}`}</Ltr> : null,
        },
        { label: t('profile.field.hireDate'), value: dates.civil(employee.hire_date) },
      ]}
    />
  );
}

/** Country code → its name in the active language (`SA` → "السعودية"); falls back to the code. */
function useRegionNames() {
  const { locale } = useBilingual();
  return (code: string) => {
    try {
      return new Intl.DisplayNames([locale], { type: 'region' }).of(code) ?? code;
    } catch {
      return code;
    }
  };
}

function DocumentsTab({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { state, reload } = useApiLoad(() => peopleApi.listDocuments(client, employeeId), [client, employeeId]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (state.data.items.length === 0) {
    return <EmptyState icon={FileTextIcon} title={t('profile.docs.emptyTitle')} description={t('profile.docs.empty')} headingLevel={2} />;
  }
  return (
    <div className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)} role="region" aria-label={t('profile.docs.caption')} tabIndex={0}>
      <table className="w-full text-sm">
        <caption className="sr-only">{t('profile.docs.caption')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{t('profile.docs.type')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.number')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.issue')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.expiry')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.state')}</th>
            <th scope="col" className={thClasses}>{t('profile.docs.place')}</th>
          </tr>
        </thead>
        <tbody>
          {state.data.items.map((doc) => (
            <tr key={doc.id} className="border-t border-border">
              <th scope="row" className={thClasses}>{t(`docType.${doc.type}`)}</th>
              <td className={tdClasses}>{doc.number_last4 ? <Ltr>{`••••${doc.number_last4}`}</Ltr> : <NotSet />}</td>
              <td className={cn(tdClasses, 'whitespace-nowrap')}>{doc.issue_date ? dates.recorded(doc.issue_date) : <NotSet />}</td>
              <td className={cn(tdClasses, 'whitespace-nowrap')}>{doc.expiry_date ? dates.recorded(doc.expiry_date) : <NotSet />}</td>
              <td className={tdClasses}>
                <ExpiryBadge expiry={doc.expiry_date?.gregorian ?? null} today={today} />
              </td>
              <td className={tdClasses}>{doc.issuing_place ?? <NotSet />}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function ContractTab({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const { state, reload } = useApiLoad(() => peopleApi.listContracts(client, employeeId), [client, employeeId]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (state.data.items.length === 0) {
    return <EmptyState icon={FileTextIcon} title={t('profile.contract.emptyTitle')} description={t('profile.contract.empty')} headingLevel={2} />;
  }
  return (
    <div className="flex flex-col gap-6">
      {state.data.items.map((contract) => (
        <section key={contract.id} className="rounded-card border border-border p-4">
          <DetailList
            items={[
              { label: t('profile.contract.type'), value: t(`contractType.${contract.type}`) },
              {
                label: t('profile.contract.jobTitle'),
                value: contract.job_title_ar && contract.job_title_en ? pick(contract.job_title_ar, contract.job_title_en) : null,
              },
              { label: t('profile.contract.start'), value: dates.civil(contract.start_date) },
              { label: t('profile.contract.end'), value: contract.end_date ? dates.civil(contract.end_date) : null },
              { label: t('profile.contract.probationEnd'), value: contract.probation_end ? dates.civil(contract.probation_end) : null },
              {
                label: t('profile.contract.notice'),
                value: contract.notice_period_days !== null ? t('profile.contract.noticeDays', { n: contract.notice_period_days }) : null,
              },
              { label: t('profile.contract.weeklyHours'), value: contract.weekly_hours ?? null },
            ]}
          />
        </section>
      ))}
    </div>
  );
}

function HistoryTab({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const { state, reload } = useApiLoad(() => peopleApi.listEvents(client, employeeId), [client, employeeId]);
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={2} />;
  if (state.data.items.length === 0) {
    return <EmptyState icon={HistoryIcon} title={t('profile.history.emptyTitle')} description={t('profile.history.empty')} headingLevel={2} />;
  }
  const events = [...state.data.items].sort((a, b) => b.effective_date.localeCompare(a.effective_date));
  return (
    <ol aria-label={t('profile.history.caption')} className="flex flex-col gap-3 border-s-2 border-border ps-4">
      {events.map((event) => (
        <li key={event.id} className="flex flex-col gap-0.5">
          <span className="text-sm font-medium">{t(`eventType.${event.type}`)}</span>
          <span className="text-xs text-muted-foreground">{dates.civil(event.effective_date)}</span>
          {event.note_ar && event.note_en ? <span className="text-sm">{pick(event.note_ar, event.note_en)}</span> : null}
        </li>
      ))}
    </ol>
  );
}

function OrgTab({ employee }: { employee: Employee }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const reports = useApiLoad(
    () => peopleApi.listEmployees(client, { manager_id: employee.id, limit: 100 }),
    [client, employee.id],
  );
  const linkClasses = 'rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';
  return (
    <div className="flex flex-col gap-6">
      <DetailList
        items={[
          { label: t('profile.field.legalEntity'), value: pick(employee.legal_entity.name_ar, employee.legal_entity.name_en) },
          { label: t('profile.field.orgUnit'), value: employee.org_unit ? pick(employee.org_unit.name_ar, employee.org_unit.name_en) : null },
          { label: t('profile.field.position'), value: employee.position ? pick(employee.position.name_ar, employee.position.name_en) : null },
          {
            label: t('profile.field.manager'),
            value: employee.manager ? (
              <Link href={PEOPLE_PATHS.employee(employee.manager.id)} className={linkClasses}>
                {pick(employee.manager.full_name_ar, employee.manager.full_name_en)}
              </Link>
            ) : null,
          },
        ]}
      />
      <section aria-labelledby="reports-heading" className="flex flex-col gap-2">
        <h2 id="reports-heading" className="text-base font-semibold">
          {t('profile.field.reports')}
        </h2>
        {reports.state.status === 'loading' ? (
          <LoadingState lines={2} />
        ) : reports.state.status === 'failed' ? (
          <ApiFailureState failure={reports.state.failure} onRetry={reports.reload} headingLevel={3} />
        ) : reports.state.data.items.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t('profile.noReports')}</p>
        ) : (
          <ul className="flex flex-col gap-1">
            {reports.state.data.items.map((report) => (
              <li key={report.id}>
                <Link href={PEOPLE_PATHS.employee(report.id)} className={linkClasses}>
                  {pick(report.full_name_ar, report.full_name_en)}
                </Link>{' '}
                <span className="text-xs text-muted-foreground">
                  <Ltr>{report.employee_code}</Ltr>
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
